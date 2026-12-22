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

To run one test alone, give its name as the report prints it: `encantis test clamp.ents --only "clamp keeps a value in range"`. A name that no test has is an error that lists the near ones.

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

The tests of a file run in the order they're written, on one instance of the module, so what one test leaves in a global or in memory is there for the next. The nested tests are reported as `rectangles > one row` and `rectangles > no rows`, and `--only "rectangles"` runs both. A test that fails when it's run alone depends on one before it: here the last one does, as `calls` is then 0.

A global declared with no value, `global gen: *mut Rng`, is set by the program before anything reads it. A test that reads it too early fails, with the global's name and the line. Once one test sets it, it stays set for the next ones of the file, as everything else does. So a test that forgets to call `init()` passes after one that calls it: to see that a test does its own, run it alone, with `encantis test <file> --only "<name>"`.

An `assert` can also go in ordinary code. There it traps when it fails, which is how a function states what it requires of its arguments.

## Checking

`encantis check` checks a program, its tests included, without building it, and prints each error as `file:line:col: message`. Where the fix is clear, the message says what to write.

```ents
func scale(x: f32, k: i64) -> f32 => x * k
```

```errors
an integer never becomes a float implicitly: write k to f32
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
| `encantis wasm file.ents --release --size` | prints its size before and after, compressed too, and writes no file (add `-o` to write it) |
| `encantis wasm file.ents --release --functions` | prints the bytes of each function, largest first |
| `encantis wasm file.ents --release --compare old.wasm` | prints the functions that differ from another build, with their bytes before and after |
| `encantis wasm file.ents --release --expect old.wasm` | the same, and fails unless the build is exactly those bytes |
| `encantis lib file.ents -o dir` | the release build as a C library, for native apps (`--debug`: unoptimized) |
| `encantis run file.ents` | runs a WASI program |

Encantis's output is already close to what you'd write by hand, so the optimizer mostly removes what's left: unused functions, and the locals that WebAssembly's structured control flow needs. A small program like [Lantern](../examples/browser/), a whole game, is 7 KB.

## What it compiles to

A normal build has no tests in it: not a byte. `encantis test` makes a build of its own, where each test is a function, `$__test1`, `$__test2` and so on, exported for the runner, and a failed `assert` calls an imported `$__assert_fail` with its place in the source before it traps, so the report can show the line. In ordinary code an `assert` is an `if` and an `unreachable`: a check that traps when it fails, whatever the build.

```ents
func clamp(x: i32, lo: i32, hi: i32) -> i32 => min(max(x, lo), hi)

export func checked_div(a: u32, b: u32) -> u32 {
  assert b != 0
  return a / b
}

export func clamped(x: i32) -> i32 => clamp(x, 0, 10)

test "clamp" {
  assert clamp(5, 0, 10) == 5
}
```

```wat
(func $clamp (param $x i32) (param $lo i32) (param $hi i32) (result i32)
  (local $__min_0_47 i32)
  (select (local.tee $__min_0_47 (select (local.get $x) (local.get $lo) (i32.gt_s (local.get $x) (local.get $lo))))
    (local.get $hi)
    (i32.lt_s (local.get $__min_0_47) (local.get $hi))))
(func $checked_div (param $a i32) (param $b i32) (result i32)
  (if (i32.eqz (i32.ne (local.get $b) (i32.const 0))) (then (unreachable)))
  (i32.div_u (local.get $a) (local.get $b)))
```

`min` and `max` of integers are each a comparison and a `select`, with no branch.

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `test "name" { ... }` | nothing in a normal build; `$__test1`, exported, in a test build | free |
| `assert c` in a test | `(if (i32.eqz c) (then (call $__assert_fail (i32.const offset)) (unreachable)))` | check |
| `assert c` in ordinary code | `(if (i32.eqz c) (then (unreachable)))` ([more](wasm.md#what-adds-a-check)) | check |
| `min(a, b)`, `max(a, b)` of integers | a comparison and a `select` ([more](wasm.md#builtins)) | several |
| `-O`, `--release` | binaryen's passes: unused functions, and spare locals and blocks, removed | free |

That's the language. From here, [the reference](../docs/encantis.md) has every detail, the [examples](../examples/) show it at work, and the [devlog](../devlog/) says where it's going.

<!-- spec:end -->
