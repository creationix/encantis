---
kind: Essay
date: 27 December 2026
description: Blood is a new systems language with Rust's memory model and no lifetime syntax. What it shares with Encantis, how it borrows without lifetimes, where Encantis's memory safety stands, what it can learn in its own spirit, and when to choose each.
image: /site/share.png
---
# Encantis and Blood

Blood came out on the 22nd of December: a general-purpose systems language from Anomaly, the company behind OpenCode, with a compiler written in itself, native code and WebAssembly as its targets, and a memory model like Rust's. Within days it had thousands of stars, and a fair question arrived with it: if a language can now offer memory safety with no garbage collector and no lifetimes, and compile to WebAssembly, is there still a reason for Encantis?

There is, and the reason is the same as it was. But the question deserved a close reading of Blood rather than a dismissal, so this post is three things: what Blood is and how it gets Rust's safety without lifetime annotations, where Encantis's own memory safety stands today, including where it is weak, and what Encantis can take from Blood without becoming a different language.

Everything said about Blood here is from its repository's `dev` branch and its published guides on the 27th of December, at version 0.0.22. Blood is pre-alpha and says so: its ownership checker still accepts some unsafe programs, and nothing about it is stable.

## One goal, two answers

Both languages want the same thing from a program: what it costs should be visible in what you wrote, and there should be no runtime standing between the source and the machine. Neither has a garbage collector, a hidden allocator or code the source didn't ask for. From there they answer a different question.

| | Blood | Encantis |
|---|---|---|
| What it is | a general-purpose systems language, native first, with WebAssembly as a target | a better WebAssembly, designed from wasm's instructions up |
| Model of memory | the heap with owners: a `Vec` owns a buffer, a `Box` owns one value, and an owner frees what it owns | wasm's: values in registers, bytes in one linear memory, and nothing freed unless a function frees it |
| A string | 24 bytes: a pointer, a length and a capacity, with up to 23 bytes held inside | a slice: an address and a length, 8 bytes, over bytes in memory |
| Types | nominal, in packages with `pub` and `priv`, with traits and `@derive` | structural, with compile-time parameters and no traits |
| Safety comes from | an ownership checker: one writer or many readers, checked across borrows | confinement to linear memory, indexes that are proven or explicitly checked, and host values checked where they come in |
| Effects | a function lists the services it needs and the errors it raises, and a test supplies its own | none: a module's world is what it imports |
| Arithmetic | overflow checked in every build | wraps, as wasm's instructions do |
| Toolchain | LLVM and Clang, with `wasm-ld` for WebAssembly | one self-contained binary, with binaryen built in |
| Libraries | a large standard library and packages for HTTP, SQL, UI and more | a small library of containers, parsers and ciphers, and games as examples |

The second row is the real divide. Blood's answer to "who frees this?" is an owner. Encantis's answer is that nobody does: a program reserves memory with `data`, or takes it from a stack that a function marks and returns to, and the bytes stay valid for as long as the module runs. That is a weaker promise than Blood's, and a much cheaper one. The rest of this post is about exactly how much weaker, and what can be done about it.

## How Blood borrows without lifetimes

Rust makes you name a lifetime when a reference has to outlive the function that borrowed it: `fn longest<'a>(x: &'a str, y: &'a str) -> &'a str`. Blood never writes one. From its ownership guide, this is how it manages that.

**The call says what it does to a value.** A plain argument is lent for reading, `f(mut x)` lends it for writing, and `f(move x)` hands it over, after which `x` is gone until it is assigned again. There is no reference-counting hiding anywhere, and a copy is always written as `.clone()`.

**Every view remembers where it came from.** Blood calls a read-only borrow a *view*, and a slice of a string or a vector is one. Blood tracks each view's *origins*: the local, or the path into a local, that it looks into. A loan lasts until the last line that uses the view, as Rust's loans do since 2018.

**A live view protects its source.** While a view is live, the place it came from can't be written through, while its sibling fields still can be (the error is `live_view`). A `mut` call conflicts only with the places the function it calls actually changes.

**A returned view is tied to an argument.** A function can return a slice of a string it was given, and its result says so in its type:

```blood
fn longer(x: str, y: str) -> view str {
    if x.len() >= y.len() { x } else { y }
}
```

The view carries its sources' origins back to the caller, which must then keep the lender alive. A view of a *local* can't be returned at all (`view_escapes`), and a slice allocated inside an arena block is confined to that block (`region_escape_return`).

**Views can be held, within limits.** A local, a `view T` field or a `Vec<view str>` can hold a view, and each keeps the lender alive for as long as it does.

So Blood has no lifetime syntax because it never needs to *name* a lifetime. Within a function, origins are tracked as an analysis over places, not written as types. Across a call, there is one rule in place of a lifetime parameter: a view that comes back comes from an argument, and belongs to the caller's own value. What Rust would let you express with a named lifetime, such as a struct that holds a borrow for longer than the function that made it, Blood either confines to a scope or refuses. The price of that is a list of fourteen refusals in the guide, each with its own error code, and two words, `mut` and `move`, at call sites.

Alongside borrowing, Blood has **linear types** for things that must be released exactly once: a file descriptor, a task, a shared handle. A `defer` that releases one counts on every way out, including a failure:

```blood
fn write_line(path: str, line: str) -> () needs { std.sys.Fs } fails { std.sys.IoError } {
    let fd: std.os.Fd = std.sys.Fs.open(path, std.sys.OpenHow.Truncate)?
    defer std.sys.Fs.close_quiet(move fd)
    std.sys.Fs.write_all(fd, line)?
}
```

Encantis leaves its unsafe holes in the open, as described below. Blood instead says which *code* may be unsafe: low-level operations need `std.Unsafe`, which only the standard library, the compiler and a local package that declares `ffi` can use. A package you download can't, so it can't make or follow a raw pointer.

## Where Encantis stands

Encantis makes a different set of promises, and it's worth stating both lists plainly.

**What a module can't do, in any build:**

- Read or write outside its linear memory. A wasm engine traps on an access past the end, and that is the floor under everything else.
- Follow a null pointer by accident. Address 0 is null, no plain pointer is ever 0, and a pointer that may be absent is a different type, `?*T`, that must be checked before it's followed.
- Index out of range without saying so. An index the compiler can prove is a plain load. One it can't is a compile error unless the program says what happens then: `s[i] ?? 0` gives a fallback and `if let p = &s[i]` branches. There is no form that silently checks at run time, and a write always needs a proof or a checked address. The proofs are ordinary comparisons: `for k in s.len`, `assert i < s.len`, or a ranged type such as `u32#4` for one of four.
- Be given a bad pointer by the host without noticing. A pointer or slice from the host is checked where it comes in, and with `--check-host` so is every value.

**What a module can still get wrong:**

- Read memory that a scope has freed. This is the real gap, and it's the one Blood's checker closes. The stack's guide is honest about it: freed memory keeps its contents until it is allocated again, so the mistake often passes a test.
- Write through two names for the same memory. A `*mut T` can be aliased freely, where Blood would refuse a second writer.
- Escape the checks on purpose. A many-pointer `[*]T` checks no index, and an integer becomes an address with `as`. These are deliberate: hand-written WAT can do both, and a language that can't isn't a better wasm.

<!-- spec:begin compile -->

Here is the gap in six lines, with a bump stack small enough to read in full:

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

The test passes, and this site runs it on every change. It passes, which is the problem. Nothing has used the freed bytes yet, so they still hold what was written to them. A later allocation overwrites them, in a test or in a browser, far from the function that made the mistake.

Encantis has an answer for tests: `checks_on()` makes freed and unwritten memory read as junk, so an `assert` on a value notices. It catches a great deal, and it costs a release build nothing, since only tests turn it on. What it can't catch is a path no test runs. A static answer was designed in December: a *linear* value for a mark, which must be given back exactly once on every path, so a forgotten `reset` is a compile error. It's decided and deferred to the compiler now being written in Rust, and it would catch a mark left open, but not the slice above, whose mark was released exactly once.

## What Encantis can learn

The test for any idea from Blood is Encantis's own: does it cost a release build nothing, does it need no new syntax or a kind the language already has, and is it a proof that removes a check rather than a check that's added? Four ideas pass.

**1. Track where memory came from, as a fact and not a type.** This is the most useful thing in Blood's design, and it's the part that isn't about ownership at all. Blood shows that origins can be followed through a function body as an analysis over places, with no lifetime in any signature. Encantis already has a pass that proves an index by remembering facts such as `i < s.len` until one of the two is assigned again. The same pass can remember a second kind of fact: a pointer or slice made after a `mark()` was born in that scope. With that, two mistakes become certain instead of lucky. A `return` of storage from a scope that the function's own `defer release(scope)` frees is an error every time, as in `doubled` above. So is a use after a `reset`. Neither changes a byte of the output, and neither asks a signature to change: the fact lives and dies inside one function. For this the compiler has to know what allocates, so allocation must be a builtin of the language rather than a function it recognises by name in a library. That's already the plan for the Rust compiler. Blood's own arena block refuses exactly this return (`region_escape_return`), which suggests the rule is worth having even beside a full checker.

**2. Make the two-line scope a checked region, in the simplest way.** Blood writes an arena as a block, `provide { std.mem.Arena } { ... }`, and confines what's allocated inside it to the block. Encantis writes the same thing in two lines, `let scope = mark()` and `defer reset(scope)`, which is less syntax and the same meaning. The first idea turns those two lines into a region the compiler understands, with nothing new to write. A block of its own can wait until real code asks for it.

**3. Bring back linear marks with the Rust compiler.** Blood's experience supports the design Encantis chose. Its file descriptors, tasks and shared handles are linear, released by a `defer` on every exit, and that's the shape of Encantis's marks. Encantis's version is the smaller one: `linear` is a qualifier on any type, as `mut` is, and needs no nominal type, no privacy rules and no package to belong to. Blood's linear types are sealed to the package that declares them, with rules about which realms may construct them, and that complexity is what nominal linearity costs. The obligation is the useful part, and it needs none of that.

**4. Count the places a module doesn't check.** Blood keeps `unsafe` out of downloaded packages and warns on each `dbg` left in a release build. Encantis keeps its deliberate holes, since a many-pointer and a cast from an integer are what hand-written WAT does, but it could report them: one line per unchecked index and integer-to-pointer cast, in the way `--functions` already reports the bytes of each function. A module with none is a fact worth knowing, and a module that gained one in a change is worth a second look.

Two ideas are worth considering that aren't about memory. Blood's tests take a seed and a generator, search for a failing input and shrink it to the smallest one that still fails, with a token to replay it. Encantis's tests are already inline, and a shrinking generator in the test host would cost a release build nothing. And Blood's `type Month = u8 where self >= 1 && self <= 12` checks a value as it's made. Encantis's ranged types go further where they reach, since `u32#12` is proven rather than checked and nothing tests it when the program runs. What they lack is Blood's other half: a value from outside that may be wrong, made safe by one check at the door. The cast into a ranged type, `x as u32#N`, is not checked, and a proof has to be built from comparisons by hand. A checked way in, which gives a ranged value or none, is a question worth reopening.

## What Encantis keeps, on purpose

The rest of Blood's model is Rust's, and Encantis leaves it for the same reason it leaves Rust's. Exclusive borrows would refuse the aliasing that a game's state is made of. Moves and `.clone()` would make every value's copy a decision, where an Encantis value is plain wasm values that copy because nothing else can happen to them. Owners that free would need a heap and a drop, where a bump stack and a `defer` are two lines. Checked arithmetic would add an instruction to every sum that wasm wraps for free. Effects in signatures are the right answer to a question a wasm module doesn't have, since its host is its environment and a test is a host of its own.

## When to choose which

Choose **Blood** for a program that would otherwise be Rust: a server, a command-line tool, a native app or a library with a user interface. It gives Rust's memory safety with far less written, with services a test can replace, and a standard library that reaches most of the way to a finished program. Choose it, too, to watch where systems languages are going: its combination of ownership without lifetimes, effects and built-in verification is the most complete attempt at it so far.

Choose **Encantis** when the target is WebAssembly and the bytes are the point: a browser game, a cipher, a parser, or the compute core of an app that runs in a page. A complete game, Lantern, is 6.8 KB, or 3.3 KB compressed, with no runtime under it; the SHA-256 example is 1.2 KB. Blood publishes the size of one module, a benchmark of six workloads, at 52 KB compressed. That isn't the same program as either of Encantis's, so it's a sense of scale and not a ratio, and a Blood module needs LLVM to build it. Encantis shows what each line becomes: a slice is two `i32`s and a proven index is a load, so a function can be read as the WAT it compiles to, and debugged as its source in a browser. Its language is small enough to hold in your head, and its reference says what every construct costs.

A short way to put it: if you would otherwise write Rust and wish it were shorter, look at Blood. If you would otherwise write WebAssembly text, or C aimed at the browser, Encantis is for that code. Both are pre-1.0, both are changing, and neither is a reason to give up the other.
