---
image: /site/share.png
---
# A first program

<!-- spec:begin compile -->

## Install

Download the `encantis` command for your system from the [latest release](https://github.com/creationix/encantis/releases/latest), unpack it, and put it on your `PATH`. Then:

```sh
encantis --version
```

The release also has a VS Code extension (`encantis-vscode-*.vsix`). Install it with **Extensions: Install from VSIX…** to get errors, types and completions as you type.

## Hello, world

Save this as `hello.ents`:

```ents
import "wasi_snapshot_preview1" "fd_write"
  func fd_write(fd: i32, iovs: [][]u8, written: *mut u32) -> i32

export memory

data written = mut 0:u32

export "_start" func main() {
  fd_write(1, &["Hello, ", "world!\n"], written)
}
```

And run it:

```sh
$ encantis run hello.ents
Hello, world!
```

That's a complete WASI program, and every line of it is visible in the module it compiles to:

- `import` declares a function the host provides: WASI's `fd_write`, which writes a list of byte ranges to a file descriptor.
- `export memory` lets the host read the module's memory, which is where those bytes are.
- `export "_start"` names `main` as the function a WASI host runs.
- `["Hello, ", "world!\n"]` is a list of two strings: a `[][]u8`, a slice of slices of bytes. The compiler lays out the strings and the list of their addresses and lengths in the module's data section, where `fd_write` expects them.
- `data written = mut 0:u32` declares a cell of memory, a `*mut u32`, for the count `fd_write` writes back. Only `data` declares a writable cell.

## A function and its test

Most Encantis code isn't a program a host runs, but functions a host calls. Save this as `vowels.ents`:

```ents
func is_vowel(c: u8) -> bool => c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u'

// The number of vowels in text
export func vowels(text: []u8) -> u32 {
  let n: u32 = 0
  for c in text {
    if is_vowel(c) { n += 1 }
  }
  return n
}

test "vowels counts a, e, i, o and u" {
  assert vowels("encantis") == 3
  assert vowels("") == 0
}
```

```sh
$ encantis test vowels.ents
  pass: vowels counts a, e, i, o and u

1 passed, 0 failed
```

`vowels` takes a slice of bytes, `[]u8`, and counts the ones `is_vowel` accepts. The local `n` starts at zero. After the loop, `return n` gives the count to the caller. `'a'` is the number 97, so `is_vowel` is five comparisons of numbers.

The `test` block lives next to the code it tests. `encantis test` compiles it with the module and runs it. A normal build leaves it out.

**What it became.** `encantis compile` prints the module as WebAssembly text:

```sh
encantis compile vowels.ents
```

```wat
(func $vowels (param $text_ptr i32) (param $text_len i32) (result i32)
  (local $n i32)
  (local $c i32)
  (local $__for_ptr_181 i32)
  (local $__for_left_181 i32)
  (local.set $n (i32.const 0))
  (local.get $text_ptr) (local.get $text_len)
  (local.set $__for_left_181)
  (local.set $__for_ptr_181)
  (block $break
    (loop $__next
      (br_if $break (i32.eqz (local.get $__for_left_181)))
      (local.set $c (i32.load8_u (local.get $__for_ptr_181)))
      (block $continue
        (if (call $is_vowel (local.get $c))
          (then (local.set $n (i32.add (local.get $n) (i32.const 1))))))
      (local.set $__for_ptr_181 (i32.add (local.get $__for_ptr_181) (i32.const 1)))
      (local.set $__for_left_181 (i32.sub (local.get $__for_left_181) (i32.const 1)))
      (br $__next)))
  (local.get $n) (return)
  (unreachable))
(func $vowels%entry (param i32) (param i32) (result i32)
  (if (i32.or
        (i32.and (i32.eqz (local.get 0)) (i32.ne (local.get 1) (i32.const 0)))
        (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.extend_i32_u (local.get 1)))
                  (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
    (then (unreachable)))
  (call $vowels (local.get 0) (local.get 1)))
(export "vowels" (func $vowels%entry))
```

The slice became two parameters, its address and its length, and the `for` walks a pointer along the bytes until none are left. `n` is a local, returned at the end. `is_vowel` is a plain call, and the test isn't in the module at all. The host calls `vowels` through `vowels%entry`, which checks once that the slice it was given lies in memory, and isn't at address 0 with bytes in it, before the loop trusts it. There's no allocator, runtime or startup code, because the program didn't ask for any. For the binary, use `encantis wasm vowels.ents -o vowels.wasm`, and add `--release` to optimize it for size.

That's the idea of Encantis: you can read the cost of each line from the line itself. The rest of this guide is the language that makes that comfortable. Each chapter ends with what its constructs compile to, and [Encantis and wasm](wasm.md) maps every construct to the instructions it becomes.

<!-- spec:end -->
