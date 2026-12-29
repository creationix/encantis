---
image: /site/share.png
---
# Modules and the host

<!-- spec:begin compile -->

A program is one or more source files. The compiler joins them into one WebAssembly module, and a host runs it: a web page, Node, a WASI runtime, or a native app.

## Several files

A file exports what other files may use, and imports what it uses by name. Import paths are relative and leave out the `.ents`.

<!-- file: util.ents -->

```ents
export func add(a: i32, b: i32) -> i32 => a + b
export func mul(a: i32, b: i32) -> i32 => a * b
```

<!-- file: main.ents -->

```ents
import "./util" ("add" "mul")

// (a + b) squared.
export func square_sum(a: i32, b: i32) -> i32 {
  let sum = add(a, b)
  return mul(sum, sum)
}

test "square_sum" {
  assert square_sum(3, 4) == 49
}
```

`encantis compile main.ents` finds `util.ents` from the import. In the module, `add` and `mul` are ordinary functions, called directly. Only the entry file's exports reach the host: `util.ents` exports `add` so that `main.ents` can import it, and the host sees only `square_sum`.

A constant is shared the same way: `export def limit = 64` in one file, and `import "./util" ("limit")` in another. It's a number the compiler puts in at each use, so the host sees no export of it.

So is a type: `export type Point = (x: f32, y: f32)`, and `import "./shapes" ("Point")`. An enum's variants are names of their own, so import the ones you build: after `export enum Shape { Dot, Circle(r: f32) }`, `import "./shapes" ("Shape" "Circle")` lets you write `Circle(2.0)`. Taking a `Shape` apart with `if let` needs no import.

To give an import another name, write its declaration after the quoted one: `import "./util" "add" func plus(a: i32, b: i32) -> i32`. The compiler checks the types against what the other file really exports, and a difference is an error at the import.

## The library

The compiler comes with a library of modules, imported by name: `io` and `text` for WASI programs, `stack` for memory, `vec`, `set`, `map` and `sort`, and fixed-capacity containers. [The reference](../docs/encantis.md#13-the-library) lists them.

## Calling the host

A function the host provides is imported with a module name and a field name, the two names WebAssembly uses.

```ents
import "env" "log" func log(msg: []u8)

export memory

export func main() {
  log("Hello from Encantis!\n")
}
```

A slice reaches the host as two numbers: the address and the length of the bytes. `export memory` lets the host read them. In JavaScript:

```js
const { instance } = await WebAssembly.instantiateStreaming(fetch("hello.wasm"), {
  env: {
    log: (ptr, len) => console.log(new TextDecoder().decode(
      new Uint8Array(instance.exports.memory.buffer, ptr, len))),
  },
})
instance.exports.main()
```

Every value crosses the boundary as WebAssembly numbers, in the order the types list them: a struct as its fields, a slice as its address and its length. What the host sees is in the signature, and nothing is converted behind your back. A pointer or a slice the host passes in is checked once, where it comes in: it must lie in memory, and a plain pointer can't be 0, or the call traps. Calls from inside the module skip the check.

## WASI

A WASI program imports the functions it needs from `wasi_snapshot_preview1`, exports `memory`, and exports `_start` for the runtime to run. `encantis run` runs one, with standard input and output, arguments and environment.

```ents
import "wasi_snapshot_preview1" "fd_write"
  func fd_write(fd: i32, iovs: [][]u8, written: *mut u32) -> i32

export memory

def stdout = 1

data written = mut 0:u32

func greet(name: []u8) {
  fd_write(stdout, &["Hello, ", name, "!\n"], written)
}

export "_start" func main() {
  greet("world")
}
```

`&["Hello, ", name, "!\n"]` is a list of byte ranges laid out in memory: `"Hello, "`, `name` and `"!\n"`, which is exactly the list `fd_write` writes in one call. The library's `io` module wraps this up, along with reading and command-line arguments.

## Native apps

`encantis lib` turns a program into a C library: WebAssembly translated to C by wabt's `wasm2c`, with a small C interface for each export that a native program can call. It translates the release build, the same program `encantis wasm --release` gives a web page, so one Encantis module runs in a web page and in an iOS, Android or desktop app, from the same source. `--debug` translates the unoptimized module instead.

```sh
encantis lib generator.ents -o generator-lib
```

## What it compiles to

The module is wasm's module, and each declaration is one of its sections: an `import` is a wasm `import`, `export memory` exports the memory, `global` is a wasm `global`, and a string or `data` is a data segment. A function imported from another file of the program is no import at all: it is a function of the same module, and a call of it is a `call`. A call of the host is a `call` too, of the imported function.

```ents
import "env" "log" func log(msg: []u8)
import "env" "now" func now() -> f64

export memory

global ticks: u32 = 0

export func main() {
  ticks += 1
  log("hi\n")
}

export "elapsed" func since(start: f64) -> f64 => now() - start
```

```wat
(import "env" "log" (func $log (param $msg_ptr i32) (param $msg_len i32)))
(import "env" "now" (func $now (result f64)))
(memory (export "memory") 1)
(func $main
  (global.set $ticks (i32.add (global.get $ticks) (i32.const 1)))
  (call $log (i32.const 8) (i32.const 3)))
(func $since (param $start f64) (result f64)
  (f64.sub (call $now) (local.get $start)))
(global $ticks (mut i32) (i32.const 0))
(export "main" (func $main))
(export "elapsed" (func $since))
(data (i32.const 8) "hi\0a")
```

`"hi\n"` is three bytes at address 8, so the slice given to `log` is the two constants 8 and 3.

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `import "env" "log" func log(msg: []u8)` | `(import "env" "log" (func $log (param i32 i32)))` ([more](wasm.md#the-module)) | free |
| `import "./util" (...)` | nothing: `util`'s functions are in the same module | free |
| `export func f`, `export "name" func f` | `(export "f" (func $f))`, `(export "name" (func $f))` | free |
| an export that takes a pointer or a slice | an `%entry` function that checks it once, then calls `f`; none for a `?[*]T` or `?*[!]T`, which has nothing to check | check |
| an import that returns a pointer or a slice | a function around it that checks the result | check |
| `export memory` | `(memory (export "memory") 1)` | free |
| `global ticks: u32 = 0` | `(global $ticks (mut i32) (i32.const 0))`, read with `global.get` | free |
| a string, `data` | a `(data (i32.const 8) "...")` segment and its address | free |
| `&["Hello, ", name, "!\n"]` | a list of address and length pairs in a data segment, laid out when compiled; `name`'s pair is two `i32.store`s into it at each call | several |

Next: [testing and tools](testing.md).

<!-- spec:end -->
