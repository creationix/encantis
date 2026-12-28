# Encantis

Encantis is a better wasm: a systems programming language designed from WebAssembly's instructions up. Each type is a few wasm values, each operator is the instruction its types pick, and each statement is a structured block, so what a line costs is plain from the line. It gives you direct control of memory and explicit types, and compiles to small wasm modules with no runtime.

| Encantis | wasm |
|---|---|
| `a + b`, `a / b` on `u32` | `i32.add`, `i32.div_u` (`i32.div_s` on `i32`) |
| `s: []u8` | two `i32` parameters: the address and the length |
| `p.y`, with `p: *Point` and `Point = (x: f32, y: f32)` | `f32.load offset=4` |
| `s[i] ?? 0`, with `s: []u32` | `i32.lt_u` against the length, then an `if` and an `i32.load` |
| `break when c`, with `c: bool` | `br_if $break` |
| `x.f(a)`, `larger(a, b)` of a [generic](learn/comptime.md) `larger` | a plain `call` |
| `max(a, b)` on `i32` | `i32.gt_s` and a `select` |
| `big to u32`, `f within i32`, with `big: u64`, `f: f64` | `i32.wrap_i64`, `i32.trunc_sat_f64_s` |

[Encantis and wasm](learn/wasm.md) maps every construct to its instructions, and every wasm instruction back.

```ents
// Greatest common divisor, exported for the host to call.
export func gcd(a: u32, b: u32) -> u32 {
  while b != 0 {
    (a, b) = (b, a % b)
  }
  return a
}

test "gcd" {
  assert gcd(12, 18) == 6
  assert gcd(7, 0) == 7
}
```

```sh
encantis test gcd.ents              # run the inline tests
encantis wasm gcd.ents -o gcd.wasm  # compile to a wasm binary (-O to optimize)
```

## Install

Download the archive for your platform from the [latest release](https://github.com/creationix/encantis/releases/latest), unpack it, and put `encantis` (`encantis.exe` on Windows) somewhere on your `PATH`. The binary is self-contained.

| Platform              | Archive                                |
| --------------------- | -------------------------------------- |
| Linux x64             | `encantis-<version>-linux-x64.tar.gz`    |
| Linux arm64           | `encantis-<version>-linux-arm64.tar.gz`  |
| macOS (Apple silicon) | `encantis-<version>-darwin-arm64.tar.gz` |
| macOS (Intel)         | `encantis-<version>-darwin-x64.tar.gz`   |
| Windows x64           | `encantis-<version>-windows-x64.zip`     |

Each release has a `SHA256SUMS` file to check the archives against (`shasum -a 256 -c SHA256SUMS --ignore-missing`).

The macOS binaries aren't notarized yet. If macOS refuses to open the binary, clear the quarantine flag with `xattr -d com.apple.quarantine encantis`.

### VS Code extension

Install [Encantis Language](https://marketplace.visualstudio.com/items?itemName=creationix.encantis-vscode-ext) from the Marketplace (`code --install-extension creationix.encantis-vscode-ext`), or from [Open VSX](https://open-vsx.org/extension/creationix/encantis-vscode-ext) in an editor that uses it, such as VSCodium or Cursor. It adds syntax highlighting, diagnostics, hover, go to definition, formatting, and a live WAT preview. Each release also has the extension as `encantis-vscode-<version>.vsix`, to install with **Extensions: Install from VSIX…** in the command palette.

### Claude Code plugin

The [`encantis` plugin](plugins/encantis/README.md) gives Claude Code the language server (`encantis lsp`). Claude then sees the errors in a `.ents` file after each edit it makes, and can go to definitions, find references and look up types. With `encantis` on your `PATH`, run this in Claude Code:

```
/plugin install encantis --marketplace creationix/encantis
```

## Usage

```
encantis check <file>              Parse and type-check
encantis compile <file> [-o out]   Compile to WAT text
encantis wasm <file> [-o out] [-O] Compile to a wasm binary, by default a.wasm for a.ents (-O optimizes with binaryen)
encantis wasm <file> --release     Compile to the smallest wasm binary, or fail
encantis wasm <file> --source-map  Also write a source map, for a browser's DevTools
encantis wasm <file> --functions   Print the bytes of each function (--compare old.wasm: what differs from another build)
encantis test <file>               Run inline tests (--only "<name>" runs one, or a group)
encantis run <file> [args...]      Compile and run with WASI
encantis fmt <file...>             Format source files in place
encantis lsp                       Language server on stdin and stdout, for editors and agents
encantis --help                    All commands, including editor queries
encantis --version
```

## Debugging in Chrome

```sh
encantis wasm game.ents -o game.wasm --source-map   # game.wasm and game.wasm.map
```

Chrome DevTools then shows, steps through and breaks in the `.ents` source:

1. Serve `game.wasm` and `game.wasm.map` from the same folder over HTTP (`http://localhost` will do), not from a `file:` address. The map holds the text of the sources, so they need not be served.
2. Open the page, then DevTools (F12), and the **Sources** panel. The `.ents` files are in the tree on the left, beside the page's own. Cmd+P or Ctrl+P opens one by name.
3. Click a line number to set a breakpoint, and run the code. The **Call Stack** names the functions and their lines, and the buttons above it step. A trap in the console links to its line.

If only `game.wasm` is there, check that **Enable JavaScript source maps** is on in DevTools' settings, and reload the page with DevTools open.

The code is the same, byte for byte, with the flag and without it, also with `-O` and `--release`: what you debug is what you ship. The module only gets two sections after its code, its functions' names and the address of the map; `--size` gives its size without them, and with them as `mapped`. If a map can't be made or written, the build warns and writes the module without one. An optimized build jumps around more, since binaryen moves and joins code, so step through an unoptimized one. Variables show as wasm locals, without their names and types, as a source map holds only lines.

## Size-focused builds

`--release` builds the smallest module it can:

```sh
encantis wasm app.ents --release -o app.wasm
encantis wasm app.ents --release --size -o app.wasm  # and print its sizes
```

The optimizer is [binaryen](https://github.com/WebAssembly/binaryen), built into `encantis` at a pinned version (`encantis --version` names it). The same source and the same `encantis` give the same bytes on every machine. A release build runs binaryen's `-Oz` until the module stops shrinking, tries `-O3` then `-Oz` the same way, and keeps the smallest result. It never writes a module larger than the unoptimized one.

A release build is strict: if binaryen can't load, rejects the module, or fails, `encantis` exits with status 1 and writes nothing. `-O` runs `-Oz` once, and on failure it warns and writes the unoptimized module instead. Add `--strict-opt` to make that an error too.

`--size` prints the module's size before and after optimizing, and compressed with gzip -9 and brotli. Add `--json` to get one JSON object. Without `-o` it only measures, and writes no file.

```
unoptimized  3376
optimized    2242  -33.6%
gzip         1074
brotli       986
```

`--functions` prints the bytes of each function of the module, largest first, by its name in the source, and then the bytes of the data, the imports, the exports and the rest, which add up to the file. A function that binaryen inlined is counted in its callers.

```sh
encantis wasm app.ents --release --functions
encantis wasm app.ents --release --compare old.wasm   # what differs from another build
encantis wasm app.ents --release --expect old.wasm    # and exit 1 unless the bytes are the same
```

`--compare` lists each function whose size changed, with its bytes before and after, then the functions only in one of the two builds, and the totals:

```
before  after  change  function
   552    560      +8  frame
    57     65      +8  rand01

   784    800     +16  functions (5)
    70     70       0  data
     0      0       0  imports
    38     38       0  exports
     0      0       0  custom sections
    66     66       0  the rest
   958    974     +16  total
```

Functions are matched by name. A build has its functions' names in it only with `--source-map`; one without is matched by its exports, its bytes and their order, and the report says so. `--expect` is the check that a change left the output as it was: it prints `The same bytes as old.wasm: 958`, or the same listing and exits with 1. The reference's [Tools](docs/encantis.md#tools) section has the details.

Thirteen examples, the browser games among them, and `lib/text.ents` have size budgets in [`scripts/size-budgets.json`](scripts/size-budgets.json): the most bytes each one's release build may take. `bun test` (and so CI) fails when one is over. `bun run size` prints each one's sizes next to its budget. When one grows on purpose, `bun run size --update` sets every budget to the current size plus 2%.

The games that use Encantis are built and tested with each compiler change too: `bun run corpus` ([`corpus/`](corpus/README.md)).

## Documentation

- [Language reference](docs/encantis.md): semantics, the type system, and behavior.
- [Grammar](docs/grammar.md): the formal syntax.
- [Spec tests](spec/): how the language parses and checks, as markdown examples that run as tests.
- [lib](lib/): helpers for reading input, parsing text and printing, and generic containers (a growable array, a hash set, a hash map, a stable sort) on a bump stack, written in Encantis.
- [Examples](examples/): allocators, data structures, generic functions and types, crypto (BLAKE2b, SHA-2, Ed25519, Gimli), wide integers (u128) and WASI programs, each with inline tests.
- [Browser games](examples/browser/): Lantern, a small complete game (about 5 KB compressed with its host and page; keyboard, gamepad and touch), a starter template, and the host contract they share. [Play it here](https://encantis.revision.site/examples/browser/).
- [Encantis and Blood](devlog/blood.md): what each language is for, how Blood checks ownership, and when to choose Encantis.

## Development

The compiler, CLI, and VS Code extension are a [Bun](https://bun.sh) workspace:

| Package               | What it is                                       |
| --------------------- | ------------------------------------------------ |
| `packages/compiler`   | Parser, type checker, and WAT code generator     |
| `packages/cli`        | The `encantis` command                           |
| `packages/extension`  | VS Code extension and language server            |

```sh
bun install
bun run cli -- check examples/data/crit-bit/crit-bit.ents  # run the CLI from source
bun test                 # unit tests, spec/*.md, and every example's inline tests
bun run examples:all     # compile every example to WAT and wasm
bun run typecheck
bun run lint
bun run ci               # all of the above, as CI runs it
```

After editing `packages/compiler/encantis-grammar.ohm`, regenerate the bundled grammar with `bun run bundle:grammar`.

### Releasing

Releases are cut from `main` by pushing a version tag:

1. Set `version` in the root `package.json` (for example `0.2.0`) and merge that to `main`.
2. Tag the commit and push the tag: `git tag v0.2.0 && git push origin v0.2.0`. Or run the **Release** workflow by hand on `main` from the Actions tab (`gh workflow run release.yml`), which releases the `package.json` version and creates the tag.

The [release workflow](.github/workflows/release.yml) checks that the tag matches `package.json`, builds the binaries and the `.vsix`, smoke-tests each binary on its own OS, and publishes a GitHub release with the checksums. To build the same artifacts locally, run `bun scripts/build-release.ts` (they go in `release/`).

## License

Licensed under either of the [MIT license](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.

Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in this work, as defined in the Apache-2.0 license, is dual-licensed as above, without any additional terms or conditions.
