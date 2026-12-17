---
image: /site/share.png
---
# Testing and tools

<!-- spec:begin compile -->

## Tests

A `test` block is a function with a name and no parameters, written next to the code it tests. `assert` checks a condition. `encantis test` compiles the module with its tests, runs them in order, and reports each one. A normal build leaves them out.

```ents
func clamp(x: i32, lo: i32, hi: i32) -> i32 => min(max(x, lo), hi)

test "clamp keeps a value in range" {
  assert clamp(5, 0, 10) == 5
  assert clamp(-3, 0, 10) == 0
  assert clamp(42, 0, 10) == 10
}
```

When an `assert` fails, the test fails and the report shows its file, line and source:

```text
  FAIL: clamp keeps a value in range
         clamp.ents:5: assert clamp(-3, 0, 10) == 1

0 passed, 1 failed
```

`encantis test` takes a file or a directory, and exits with status 1 when a test fails, so it fits in CI as it is.

### Groups

A test can hold other tests. What it declares before them, such as constants, data or helper functions, is shared by the tests inside it.

```ents
global calls: u32 = 0

export func area(w: u32, h: u32) -> u32 {
  calls += 1
  return w * h
}

test "rectangles" {
  def wide = 10
  func strip(h: u32) -> u32 => area(wide, h)

  test "one row" {
    assert strip(1) == wide
  }
  test "no rows" {
    assert strip(0) == 0
  }
}

test "the tests share one instance of the module" {
  assert calls == 2
}
```

The tests of a file run in the order they're written, on one instance of the module, so what one test leaves in a global or in memory is there for the next. The nested tests are reported as `rectangles > one row` and `rectangles > no rows`.

An `assert` can also go in ordinary code. There it traps when it fails, which is how a function states what it requires of its arguments.

## Checking

`encantis check` checks a program, its tests included, without building it, and prints each error as `file:line:col: message`. The messages name both sides of a mismatch and, where there's an obvious fix, say what to write:

```ents
func scale(x: f32, k: i64) -> f32 => x * k
```

```errors
mismatched operands for '*': f32 and i64 (no type holds both: write a type, as in x as T)
```

## Formatting

`encantis fmt` formats files in place, in one style for everyone, so a diff shows only what changed. `encantis fmt --check` only reports the files that need it, for CI.

## Editors and agents

The VS Code extension, in each release, shows errors as you type, the type of anything you hover over, the types of `let`s you didn't write out, completions after a `.`, and go to definition, find references and rename, struct fields included. It also works in VS Code on the web.

`encantis lsp` is the same language server for any other editor, over standard input and output. A plugin for Claude Code runs it, so an AI agent editing `.ents` files sees the compiler's errors after each edit, as a person in an editor does.

## Building for release

| Command | What it gives |
|---|---|
| `encantis compile file.ents` | the module as WebAssembly text, to read |
| `encantis wasm file.ents -o file.wasm` | the binary module |
| `encantis wasm file.ents -O` | optimized with binaryen |
| `encantis wasm file.ents --release` | optimized harder, for size |
| `encantis wasm file.ents --release --size` | and prints its size before and after, compressed too |
| `encantis lib file.ents -o dir` | the release build as a C library, for native apps (`--debug`: unoptimized) |
| `encantis run file.ents` | runs a WASI program |

Encantis's output is already close to what you'd write by hand, so the optimizer mostly removes what's left: unused functions, and the locals that WebAssembly's structured control flow needs. A small program like [Lantern](../examples/browser/), a whole game, is 7 KB.

That's the language. From here, [the reference](../docs/encantis.md) has every detail, the [examples](../examples/) show it at work, and the [devlog](../devlog/) says where it's going.

<!-- spec:end -->
