---
image: /site/share.png
---
# Modules and the host

<!-- spec:begin compile -->

A program is one or more source files. The compiler joins them into one WebAssembly module, and a host runs it: a web page, Node, a WASI runtime, or a native app.

## Several files

A file exports what other files may use, and imports what it uses, with the types written out. Import paths are relative and leave out the `.ents`.

<!-- file: util.ents -->

```ents
export func add(a: i32, b: i32) -> i32 => a + b
export func mul(a: i32, b: i32) -> i32 => a * b
```

<!-- file: main.ents -->

```ents
import "./util" (
  "add" func add(a: i32, b: i32) -> i32
  "mul" func mul(a: i32, b: i32) -> i32
)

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

Write the import's types as the other file exports them: they're what a reader of this file sees, and what an editor knows of the function when it checks this file alone. The compiler checks them against what the other file really exports, and a difference is an error at the import.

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

Next: [testing and tools](testing.md).

<!-- spec:end -->
