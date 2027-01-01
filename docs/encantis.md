# Encantis Language Reference

Encantis is a systems programming language that compiles to WebAssembly. A program is one or more source files (`.ents`), and they compile to one WebAssembly module. The language gives direct control of linear memory and has explicit types, and it has no hidden runtime: no garbage collector, no built-in allocator, and no code that the source does not ask for. How a construct maps to WebAssembly is part of the language and is stated where the construct is described: a struct is held in registers, one wasm value per field; a slice is two `i32`s, an address and a length; a loop over a range is a wasm `loop`, and an index the compiler can prove in range is a plain load.

This reference describes the whole language: its syntax as it is written, what each construct means, what is an error, what traps at run time, and how values are laid out in WebAssembly. [`docs/grammar.md`](grammar.md) has the grammar in EBNF, for depth; nothing here depends on it.

## Contents

- [About This Reference](#about-this-reference)
  - [Examples](#examples)
  - [Tools](#tools)
  - [A First Program](#a-first-program)
- [Implementation Status](#implementation-status)
- [1. Lexical Structure](#1-lexical-structure)
  - [1.1 Comments and Whitespace](#11-comments-and-whitespace)
  - [1.2 Identifiers](#12-identifiers)
  - [1.3 Type Identifiers](#13-type-identifiers)
  - [1.4 Reserved Keywords](#14-reserved-keywords)
  - [1.5 Literals](#15-literals)
  - [1.6 Statements and Line Breaks](#16-statements-and-line-breaks)
- [2. Type System](#2-type-system)
  - [2.1 Unified Value Model](#21-unified-value-model)
  - [2.2 Primitive Types](#22-primitive-types)
  - [2.3 Value vs Reference Types](#23-value-vs-reference-types)
  - [2.4 Fixed Arrays (Value Type)](#24-fixed-arrays-value-type)
  - [2.5 Pointer Types](#25-pointer-types)
  - [2.6 Slices](#26-slices)
  - [2.7 Tuple Types](#27-tuple-types)
  - [2.8 Struct Types](#28-struct-types)
  - [2.9 Enum Types (Algebraic Data Types)](#29-enum-types-algebraic-data-types)
  - [2.10 Type Conversions](#210-type-conversions)
  - [2.11 Type Names](#211-type-names)
  - [2.12 Limits](#212-limits)
  - [2.13 Brands](#213-brands)
- [3. Declarations](#3-declarations)
  - [3.1 Definitions (`def`)](#31-definitions-def)
  - [3.2 Data Declarations (`data`)](#32-data-declarations-data)
  - [3.3 Variables](#33-variables)
  - [3.4 Functions](#34-functions)
  - [3.5 Inlining](#35-inlining)
- [4. Expressions & Operators](#4-expressions--operators)
  - [4.1 Arithmetic Operators](#41-arithmetic-operators)
  - [4.2 Bitwise Operators](#42-bitwise-operators)
  - [4.3 Comparison Operators](#43-comparison-operators)
  - [4.4 Unary Operators](#44-unary-operators)
  - [4.5 Assignment and Compound Assignment](#45-assignment-and-compound-assignment)
  - [4.6 Pointer Operations](#46-pointer-operations)
  - [4.7 Bounds-Checked Indexing](#47-bounds-checked-indexing)
  - [4.8 Slice/Range Syntax](#48-slicerange-syntax)
  - [4.9 Method-Call Syntax](#49-method-call-syntax)
- [5. Statements & Control Flow](#5-statements--control-flow)
  - [5.1 Conditionals](#51-conditionals)
  - [5.2 Loops](#52-loops)
  - [5.3 Control Statements](#53-control-statements)
- [6. Pattern Matching](#6-pattern-matching)
  - [6.1 Pattern Forms](#61-pattern-forms)
  - [6.2 Patterns in Function Signatures](#62-patterns-in-function-signatures)
  - [6.3 If-Let Bindings](#63-if-let-bindings)
  - [6.4 Let Destructuring](#64-let-destructuring)
- [7. Modules](#7-modules)
  - [7.1 Imports](#71-imports)
  - [7.2 Exports](#72-exports)
  - [7.3 Memory Declarations](#73-memory-declarations)
- [8. Generics](#8-generics)
  - [8.1 Compile-Time Parameters](#81-compile-time-parameters)
  - [8.2 Calling a Generic Function](#82-calling-a-generic-function)
  - [8.3 Requirements](#83-requirements)
  - [8.4 Instances](#84-instances)
  - [8.5 Generic Types](#85-generic-types)
  - [8.6 Comptime Function Parameters](#86-comptime-function-parameters)
  - [8.7 Comptime Value Parameters](#87-comptime-value-parameters)
  - [8.8 Generics Across Modules](#88-generics-across-modules)
  - [8.9 Not Implemented](#89-not-implemented)
  - [8.10 How This Is Compile-Time Evaluation](#810-how-this-is-compile-time-evaluation)
- [9. Memory Model](#9-memory-model)
  - [9.0 Data Layout](#90-data-layout)
  - [9.1 Registers and Memory](#91-registers-and-memory)
  - [9.2 By-Value vs By-Reference Passing](#92-by-value-vs-by-reference-passing)
  - [9.3 WASM Type Mapping](#93-wasm-type-mapping)
  - [9.4 Slice Construction](#94-slice-construction)
  - [9.5 Array Type Conversions](#95-array-type-conversions)
  - [9.6 Structs and Slices in Memory](#96-structs-and-slices-in-memory)
  - [9.7 Traps](#97-traps)
- [10. Builtin Functions](#10-builtin-functions)
  - [10.1 Numeric Builtins](#101-numeric-builtins)
  - [10.2 Integer Builtins](#102-integer-builtins)
  - [10.3 Memory Builtins](#103-memory-builtins)
  - [10.4 Sizes](#104-sizes)
  - [10.5 Memory Views](#105-memory-views)
- [11. WebAssembly Reference](#11-webassembly-reference)
  - [11.1 Widening Instructions (implicit)](#111-widening-instructions-implicit)
  - [11.2 Explicit Cast Instructions](#112-explicit-cast-instructions)
  - [11.3 Control Flow Instructions](#113-control-flow-instructions)
  - [11.4 Memory Access](#114-memory-access)
  - [11.5 Functions the Compiler Adds](#115-functions-the-compiler-adds)
- [12. Tests](#12-tests)
  - [12.1 Writing a Test](#121-writing-a-test)
  - [12.2 `assert`](#122-assert)
  - [12.3 Groups](#123-groups)
  - [12.4 Declarations in a Test](#124-declarations-in-a-test)
  - [12.5 Running Tests](#125-running-tests)
  - [12.6 The Test Host](#126-the-test-host)
- [13. The Library](#13-the-library)
  - [13.1 Importing a Library Module](#131-importing-a-library-module)
  - [13.2 `io`: Input and Output over WASI](#132-io-input-and-output-over-wasi)
  - [13.3 `text`: Parsing Bytes](#133-text-parsing-bytes)
  - [13.4 `stack`: A Bump Allocator](#134-stack-a-bump-allocator)
  - [13.5 `vec`: A Growable Array](#135-vec-a-growable-array)
  - [13.6 `fixedvec`, `ring`, `bits` and `fixedalloc`: Fixed Capacity](#136-fixedvec-ring-bits-and-fixedalloc-fixed-capacity)
  - [13.7 `set` and `map`: Hashing](#137-set-and-map-hashing)
  - [13.8 `sort`: Sorting](#138-sort-sorting)
- [14. Examples](#14-examples)
  - [14.1 Hello, World](#141-hello-world)
  - [14.2 Fibonacci](#142-fibonacci)
  - [14.3 Sum of a Slice](#143-sum-of-a-slice)
  - [14.4 Hex Digits](#144-hex-digits)
  - [14.5 Looking Up a Record](#145-looking-up-a-record)
  - [14.6 Month Names](#146-month-names)
  - [14.7 A Generic Function](#147-a-generic-function)
  - [14.8 Complete Programs](#148-complete-programs)
- [15. Future Additions](#15-future-additions)
  - [15.1 SIMD Support](#151-simd-support)
  - [15.2 Comptime Evaluation](#152-comptime-evaluation)
  - [15.3 Module System](#153-module-system)
  - [15.4 Operator Overloading via Method Calls](#154-operator-overloading-via-method-calls)
  - [15.5 Closures](#155-closures)

## About This Reference

### Examples

Source code is shown in `ents` code blocks. The examples that the compiler can process are run by the project's test suite (`bun test spec`). Each is parsed and checked, and a whole program that imports no other source file is also compiled to WebAssembly and validated, and its `test` blocks are run. So an `assert` in such an example states what the compiled program computes. An example that imports a source file (`import "./stats"`, `import "./lib/vec"`) is checked by itself, its imports taken as they are written ([Source modules](#source-modules)), and is not compiled or run by the suite.

- An example is a whole module, which the test suite checks as it stands. Only the example of a design that is not implemented can be a fragment: a few statements, or a declaration that uses names declared elsewhere.
- A design example whose syntax the parser accepts is run by the suite too, parsed or checked only, so that its syntax stays what the design says; its comment says that it is not implemented. A design example the parser refuses is not run.
- A `test "name" { ... }` block shows results with `assert` ([Tests](#12-tests)).
- A code block marked `errors` after an example says that the example is refused. Each of its lines is the gist of one error the compiler reports, in the order reported; the full message can say more. The checker reports in passes, each in source order:
  1. the module's capitalised names, one declared twice (a type, an enum, a variant or a generic type, [2.9](#how-variants-are-named)); then generic types: what is wrong with their parameters, then any that applies itself to a growing argument ([8.5](#85-generic-types));
  2. `type` and `enum` declarations and the types that imports name, then what an import writes of a type, compared with the export ([7.1](#types-of-another-file));
  3. every other declaration, whatever its kind: imports, `def`s, globals (`global initializer must be a compile-time constant`), `data` (`data value must be a literal ...`), functions' parameter and result types (of module functions; a nested function's are checked with the body that declares it, pass 6) and a generic's comptime parameters, with the limits on these, such as an array's size or the registers a signature takes ([2.12](#212-limits)); a second function of a name, and a generic that takes the name of a function, are reported at the one declared second;
  4. export names: one used twice, or one that begins with `test:` ([7.2](#72-exports));
  5. the names of tests: a test whose name is empty, and two tests exported under one name ([12.6](#126-the-test-host));
  6. the bodies of functions and tests. These checks include the values a function returns and errors at its calls of generics, such as a comptime function argument of the wrong type ([8.6](#86-comptime-function-parameters));
  7. the instances of generics, in the order they are made ([8.3](#83-requirements)).

  So an error in a later function's parameter type is listed before one in an earlier function's body. A generic type's body is checked where the type is applied, so the body of one never applied is not checked at all ([8.5](#85-generic-types)). An expression that is refused takes a type that fits wherever it is used, so its uses add no error of their own: one mistake is one error. That holds for a name nothing declares, a member or a tuple index the value has not, a call of what is no function, a builtin given the wrong number or kind of operands, an index or a range bound that is no integer, a range of what has none, branches that disagree, and the names of a pattern that does not fit its value, which are declared all the same. A type that holds a part that did not resolve is shown as it is written (`*[4]Nope`), and the suggestion of an unknown name (`did you mean 'Pair'?`) is a name that could stand there: a type's for a type, and for any other name one of its own case.
- A code block marked `ents same-wasm` after an example is a second program that compiles to exactly the same `.wasm` file. This is how the reference shows that a feature costs nothing.
- A `text` block holds output, a grammar summary or code for another language, and a `wat` block the WebAssembly text a program compiles to.
- A feature that is designed but not implemented is labelled **Not implemented** where it is described, and its examples are not working code. [Implementation Status](#implementation-status) lists every such feature.

### Tools

The compiler's command-line tool is `encantis`:

| Command | What it does |
|---|---|
| `encantis check <file>` | Parses and checks a program, its `test` blocks included; prints each error as `file:line:col: message`; `--unchecked` lists the places where the program is taken at its word |
| `encantis compile <file> [-o out.wat]` | Writes the program as WebAssembly text (WAT) |
| `encantis wasm <file> [-o out.wasm]` | Writes the binary module, without `-o` next to the source (`a.wasm` for `a.ents`, and `prog.wasm` for a source named `prog`: the source is never written over); `-O` also optimizes it with binaryen, `--release` optimizes harder for size; `--size`, `--functions`, `--compare old.wasm` and `--expect old.wasm` say what its bytes are |
| `encantis lib <file> [-o dir] [--checks auto\|guard\|bounds\|none] [--debug]` | Writes the program as a C library for a native program to link (an Android or iOS app, a desktop program): wabt's `wasm2c`, installed separately, translates the release build of the binary module (as `encantis wasm --release` writes it), and the directory gets its C, its header, wasm2c's runtime, an FFI layer (`<name>-ffi.h` and `<name>-ffi.c`: each export as a plain C function that catches its own trap, for dart:ffi, JNI, Swift or C, written for a program that takes no imports) and a README that shows how to call it and build it for each platform |
| `encantis run <file> [args...]` | Compiles a WASI program, or takes a `.wasm` file as it is, and runs its `_start` export with standard input and output, the arguments after the file as the program's arguments and the environment as its own |
| `encantis test <file or directory>` | Runs the `test` blocks of each file ([Tests](#12-tests)); `--only "<name>"` runs one of them, or a group |
| `encantis fmt <file...>` | Formats source files in place; `fmt --check` only reports the files that need it, and `fmt <file> -o <out>` writes one file formatted to `out` (`-o -` to stdout), leaving it as it is |
| `encantis ast <file>` | Prints the syntax tree as JSON |

`check --unchecked` lists each place of a program that says something of an address, a length or a range that nothing checks, in any build. It refuses nothing, and changes no byte of the module: it says where to look when memory holds what it shouldn't, and a change that adds a line to it is worth a second look.

```text
$ encantis check table.ents --unchecked
table.ents:4:33: index of a many-pointer: func at(p: [*]u32, i: u32) -> u32 => p[i]
lib/stack.ents:81:78: pointer from a number: export inline func alloc_one(comptime T: type) -> *mut T => alloc(sizeof(T)) as *mut T
2 unchecked places in 2 files
```

| What it says | The place |
|---|---|
| `index of a many-pointer` | `p[i]` on a `[*]T`, read, written or with its address taken: also `xs.ptr[i]`, which leaves out the check of `xs[i]` |
| `length of a slice` | a length the program states: a range of a many-pointer `p[0..n]`, a pair `(p, n)`, and an assignment to `.len`, or to `.ptr`, which keeps the length ([9.4](#94-slice-construction)) |
| `pointer from a number` | `n as *T`. `encantis test` checks that it isn't 0 |
| `pointer to another type` | `p as *u32` of a `*u8`: that the memory holds such values, and enough of them |
| `cast to a range` | `x as u32#4`, where neither the type of `x` nor its value, if that is known, is sure to fit. `encantis test` checks it ([12.5](#125-running-tests)) |

The places are those of the program's code, in all of its modules: a test block is left out, and so is a generic that nothing calls. A place in a generic is listed once, whatever it is instantiated with. With `--json` it is an array of objects with `file`, `line`, `col`, `what` and `text`. What the host gives is on trust too, and isn't listed ([What the host sees](#what-the-host-sees)).

`lib --checks` chooses how the library checks each load and store. `guard` reserves address space around the module's memory, so an access outside it faults and traps, at no cost per access (64-bit only). `bounds` checks each access and traps, on any platform, a little slower. `none` checks no load or store and does not count the call depth: an access out of bounds reads or writes the host program's own memory, and very deep recursion crashes it. `auto`, the default, is guard pages on 64-bit and bounds checks elsewhere. Every other trap stays (`unreachable`, a failed `assert`, division by zero), and a trap returns to the host's `wasm_rt_impl_try()`. `lib` translates the release build, the program a web page runs: if binaryen cannot optimize the module, it exits with an error and writes nothing. `-O` translates binaryen's `-Oz` build instead, and `--debug` the unoptimized module.

`--check-host`, with `compile`, `wasm`, `lib`, `run` (before the file) and `test`, builds a module that checks every value the host gives where it comes in, an exported function's parameter or an imported function's result, and traps where one is not of its type: a `u8` above 255, a `bool` that is not 0 or 1, a `u32#6` that is 6 or more, an enum's tag no variant has ([What the host sees](#what-the-host-sees)). Without it the host is trusted, and the module is the same, byte for byte.

`wasm --source-map` also writes a source map next to the module, `a.wasm.map` for `a.wasm`, with which a browser's DevTools show the `.ents` source, step through it and break in it. The code is the same as without it, byte for byte, with `-O` and `--release` too; the module gets two more sections after it, its functions' names and the map's address, which `--size` counts apart (`mapped`). Where no map can be made or written, a warning says why, and the module is written without one. Each statement, call, condition and instruction that can trap has its line and column, an instance of a generic the generic's, and the body of an inline function its own. The README's "Debugging in Chrome" says how to use it.

`wasm --size` prints the module's size before and after optimizing, compressed too (without `-o` it only measures, and writes no file), `-O --strict-opt` fails rather than write an unoptimized module, and `encantis --version` prints the compiler's version. `run` refuses a module that exports no `_start` function (`a.ents exports no _start function to run: write export "_start" func main()`) or does not export its memory as `memory` (`b.ents does not export its memory as "memory", which WASI reads: write export memory`); a trap is printed as `c.ents trapped: RuntimeError: Division by zero`, and each exits with 1, as does `proc_exit` with its own status.

`wasm --functions` prints the bytes of each function of the module, the largest first, and then those of the rest of the file, which add up to its size:

```text
bytes  function
  552  frame
   96  emit
   74  init
   57  rand01
    5  commands

  784  functions (5)
   70  data
    0  imports
   38  exports
    0  custom sections
   66  the rest
  958  total
```

A function's bytes are its entry in the module's code section: its locals and its instructions, with the count of their bytes before them. Its name is the one it has in the program's WAT (`encantis compile`), which `--source-map` also gives the module: a function of an imported source file is `module$name`, a nested one `outer.inner`. The functions are those the module has, so the report is of the build asked for: without `-O` or `--release` they are the ones the compiler wrote, and an optimized build has those binaryen left. A function it inlined is not listed, and its bytes are counted in its callers. One it made of several that were alike is `name%shared`, after the first of them. The custom sections are the names and the map's address that `--source-map` adds. The rest is the types, the globals, the memory, the table, and what the file and the code section start with.

`wasm --compare old.wasm` prints what differs from another build, such as the one before a change: each function whose size is another, with its bytes before and after, the one that grew most first, then the functions only in one of the two, and the parts.

```text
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

A function whose bytes differ and whose size does not is named in a line after these (`Of other bytes and the same size (2): draw, step`), and so is a part (`data (other bytes)`). There are often many: a call names a function by its number, so one function more changes the bytes of every caller of those after it. Functions are matched by name where both modules have names. A module has them only if it was built with `--source-map`. Where the other file has none, as a release build that was committed has none, its functions are matched as `diff` matches lines, and the report says so: a function exported by the same name in both is the same function, then one of the same bytes, then one of the same length, each kept only where the order is the same in both; what lies between two of these is taken in order where both modules have as many functions there, and is listed as only in one of the two where they do not. Such a function of the other file is `function 12`, by its number.

`wasm --expect old.wasm` is `--compare` that exits with 1 unless the module is exactly those bytes. Where it is, it prints `The same bytes as old.wasm: 958`. It is the check that a change of the source, or a new compiler, left the output as it was.

As with `--size`, none of the three writes a file without `-o`, and with `--json` what was asked for is one JSON object: `functions` (each with its `name` and `bytes`) and `parts` for `--functions`, and `compare` for the other two, with `same`, `changed`, `sameSize`, `removed`, `added` and `parts`. With `-o` and `--source-map`, the module measured and compared is the one written, names included.

`<file>` is the program's entry module: the files it imports are found from it ([7.1](#71-imports)). The commands `hover`, `definition`, `references`, `symbols`, `signature` and `rename` answer an editor's questions (`hover` on a nested function says where it is declared and what it captures, `func closer: func(a: i32, b: i32) -> bool — nested in by_distance; captures center, compared (writes compared)`, and `--json` gives those as `nestedIn` and `captures`; on a variable a nested function captures, used in it, `captured from by_distance`), `meta` prints what the editor is told about a file (its symbols, types, hints and warnings) as JSON, and the VS Code extension in `packages/extension` uses the same compiler for its diagnostics and hovers.

A syntax error stops the program at its file. The commands report the first one only, as `file: Line L, col C:` followed by the source line, a caret under the place, and what could have stood there (`Expected "}"`). Function syntax Encantis does not have (a lambda, `fn`, `func` where an expression is wanted, `export` in a body) gets a sentence that says what to write instead ([Nested Functions](#nested-functions)), and so do mistakes carried over from other languages: `let mut`, a capitalised name or a keyword where a name is declared, a C dereference `*p`, a function without a body, and `if let &a`. Nothing of the program is then checked, the modules that import the file included. An `errors` block shows a syntax error by that position, `Line 2, col 44`, or by the start of what it expected, `Expected "}"`.

Besides errors, the checker gives warnings, which never stop a build: `'f' is never used` ([3](#3-declarations), also for a nested function nothing calls or gives), `'r' is a copy of p.rows[i], and what is written to it is never read: to change it in memory, write let r = &p.rows[i]` ([9.6](#96-structs-and-slices-in-memory)), `a * a is computed as u8 and can wrap before it widens to u32: write (a as u32) * a, or (a * a) as u8 if the wrap is meant` ([2.10](#implicit-widening)), `'max' replaces the builtin max in the body of 'f'` (a nested function named like a builtin, [Nested Functions](#nested-functions)), `'max' replaces the builtin max in this module` ([10](#10-builtin-functions)), `'Red' is taken by an earlier branch: this one never runs` ([Variant Patterns](#variant-patterns)), `exported function parameter 'p' uses [*] many-pointer — consider []u8 slice for a safe API` ([7.2](#what-the-host-sees)) and `imported generic types are resolved only when the program is checked`, also of `imported defs` and `imported names` ([7.1](#source-modules)). The editor and `meta` show them, and `check`, `compile`, `wasm`, `lib`, `run` and `test` print them to standard error as `file:line:col: warning: message`, in the order of the source, when the program has no error. `check --json` gives them as `warnings`.

### A First Program

<!-- spec:begin compile -->

```ents
func is_vowel(c: u8) -> bool => c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u'

// The number of vowels in text
export func vowels(text: []u8) -> (count: u32) {
  count = 0
  for c in text {
    if is_vowel(c) { count += 1 }
  }
}

test "vowels counts a, e, i, o and u" {
  assert vowels("encantis") == 3
  assert vowels("") == 0
}
```

<!-- spec:end -->

A module is a list of declarations, in any order. `vowels` is exported, so the host can call it: in WebAssembly it is a function exported as `vowels` with two `i32` parameters, the address and the length of `text`, and one `i32` result. `is_vowel` is not exported, and is called directly. A slice (`[]u8`) is a view of bytes in the module's memory; `"encantis"` is laid out in memory when the program is compiled and passed as one ([2.6](#26-slices)). `'a'` is the number 97 ([Codepoint Literals](#codepoint-literals)). `vowels` names its result: `count` is a local that the function counts in and returns where its body ends ([3.4](#34-functions)). The `test` block is compiled and run only by `encantis test`.

## Implementation Status

The compiler implements everything this reference describes except what this table lists. Each of these is labelled **Not implemented** in the section that describes it.

| Feature | What the compiler does with it | Described in |
|---|---|---|
| Generic enums (`Option(T)`), `let Some(x) = opt else { ... }`, qualified variant names (`Color.Red`) | Not parsed or refused: an enum is declared with no parameters, and a `let` takes no variant pattern | [2.9](#29-enum-types-algebraic-data-types) |
| A function in an enum's payload, and a null-terminated array of an enum (`*[!]Color`) | Refused where the payload or the array type is written (`an enum payload cannot hold a function yet: (u32) -> u32, in Fn`, `a null-terminated array of an enum is not supported yet: Color`) | [Where an enum is allowed](#where-an-enum-is-allowed) |
| Patterns in function signatures, `func to_polar Point(x, y) -> Polar(d, a)` | Reads the pattern as a generic type and refuses it (`'Point' is not a generic type`) | [6.2](#62-patterns-in-function-signatures) |
| Struct constructor patterns in `if let` and `let`, `if let Point(x, y) = p`, `let Point(x, y) = p` | `if let` refuses one (`if let cannot compare a struct pattern yet: take it apart with let (x, y) = p`); in a `let` it is a syntax error. `let (x:, y:) = p` destructures a struct. `if let` takes the variant patterns of an enum | [6.3](#63-if-let-bindings), [6.4](#64-let-destructuring) |
| Destructuring a global, `global (a, b) = (1, 2)` | Refused: `global destructuring is not supported yet` | [3.3](#33-variables) |
| A type view that loads or stores, `ptr.u32` as the `u32` at `ptr`, `ptr.u32 = v` | `ptr.u32` is the memory seen as `u32`s, with `ptr`'s extent, and assigning to it is refused: write `ptr.u32[0]` and `ptr.u32[0] = v` | [Type Views](#type-views) |
| On `u128` and wider: `/`, `%`, the bit counts, and casts to and from a float | Refused (`'/' on u128 is not supported yet`, `cannot cast u128 to f64: not supported yet`) | [2.2](#22-primitive-types), [2.10](#explicit-casts) |
| Compile-time execution, `comptime expr` (`data crc = comptime fill_crc`), and compile-time `for` and `assert` | Not parsed: a syntax error | [8.10](#810-how-this-is-compile-time-evaluation), [15.2](#152-comptime-evaluation) |
| Comptime parameters other than types, integers and functions (`comptime ok: bool`); writing some comptime arguments and inferring the others; generic types whose body is several statements | Each is refused with an error | [8.9](#89-not-implemented), [8.10](#810-how-this-is-compile-time-evaluation) |
| `memory-size()` and `memory-grow(n)` | Not built in: `memory` is a keyword, so a call of either is a syntax error | [10.3](#103-memory-builtins) |
| SIMD (`v128`), a module system (`module`, `use`), operator overloading, closures that escape their function | Not parsed: a syntax error. A lambda (`\|x\| x > n`, `(x) => x + 1`) is a syntax error that says to declare a nested function, which captures the variables of its function without escaping it ([Nested Functions](#nested-functions)) | [15](#15-future-additions) |

---

## 1. Lexical Structure

A source file is UTF-8 text: comments, whitespace and the tokens between them, which are names, keywords, literals and punctuation.

### 1.1 Comments and Whitespace

Whitespace is the space, the tab, the line feed and the carriage return, so a line may end in `\n` or `\r\n`. No other character is whitespace: a form feed or a non-breaking space outside a comment or a string is a syntax error. Whitespace separates tokens and means nothing else, line breaks included ([1.6](#16-statements-and-line-breaks)). It is needed only where two tokens would otherwise run together: `let x`, not `letx`; `a+b` and `a + b` are the same, and so are `a-b` and `a - b` ([1.2](#12-identifiers)).

There are two comments:

- `//` starts a comment that runs to the end of the line.
- `/*` starts a comment that runs to the first `*/`, across lines if it has to. Block comments do not nest: in `/* a /* b */ c */` the comment ends after `b`, and `c */` is read as code.

A comment counts as whitespace, so it may stand wherever whitespace may: between any two tokens, inside a parameter list, at the end of a line. Inside a string, `//` and `/*` are text.

<!-- spec:begin compile -->

```ents
// The next line is a comment of its own.
/* So are these two,
   and the one inside the parameter list. */
func area(w: u32, /* height: */ h: u32) -> u32 {
  return w * h // the line ends the comment
}

test "comments are whitespace" {
  assert area(3, /* inline */ 4) == 12
  assert "// not a comment".len == 16
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  return 1 /* outer /* inner */ still outer? */
}
```

```errors
Line 2, col 44
```

<!-- spec:end -->

A file whose first two characters are `#!` starts with a shebang line, which is skipped as a comment, so a program can run as a script: with `#!/usr/bin/env -S encantis run` as its first line and its execute bit set, `./tee.ents` runs it. The `-S` has `env` split the words: Linux gives it all that follows its name as one argument, and without `-S` it looks for a program named `encantis run`. `#!` anywhere else, even after a space at the start of the file, is a syntax error.

<!-- spec:begin compile -->

```ents
#!/usr/bin/env -S encantis run
export func answer() -> u32 => 42

test "the first line is skipped" {
  assert answer() == 42
}
```

<!-- spec:end -->

### 1.2 Identifiers

An identifier (a name) starts with a lowercase ASCII letter `a`–`z` and goes on with ASCII letters, digits and `_`. It names a variable, a parameter, a function, a field, a `def`, a `data` block or a global: `count`, `prime32_1`, `merge_round64`, `my_var_2`, `x2`.

- A name never starts with `_`, a digit or an uppercase letter: `_count`, `2x` and `Count` are not names (`Count` is a type name, [1.3](#13-type-identifiers)); where a name is declared, a capitalised one is a syntax error that says so, `let N = 5` being `'N' starts with an upper-case letter, so it names a type; a variable's name starts with a lower-case letter: write 'n'` (`a parameter's name`, `a field's name`, ...). `_` alone is not a name either: it is a part of a binding or variant pattern, or a loop variable, that binds nothing ([6.4](#64-let-destructuring)).
- A `-` is never part of a name: `n-1` is `n` minus 1, with or without spaces, and the formatter prints every binary `-` with them.
- Names are ASCII: another letter in a name is a syntax error where it stands (`let größe = 1`, at the `ö`). A wasm name is ASCII, and so is a name of the module's exports and imports.
- A keyword is reserved only as a whole word: `if_x`, `memory_size`, `true_ish` and `format` are names ([1.4](#14-reserved-keywords)). The names of the primitive types (`u8`, `i32`, `f64`, `bool`, …) and of the builtins (`max`, `sqrt`, …) are not reserved, though naming a variable `u8` only confuses its reader.

Names are written in `snake_case`: `prime32_1`, `max_wisps`.

<!-- spec:begin compile -->

```ents
def max_size = 1024:u32

func room(used_bytes: u32) -> u32 => max_size - used_bytes   // two names, one subtraction

test "an underscore joins a name, a minus subtracts" {
  let n = 10:u32
  let n_1 = 3:u32
  assert room(24) == 1000
  assert n - 1 == 9
  assert n-1 == 9
  assert n_1 == 3
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  let _count: u32 = 1
  return 1
}
```

```errors
Line 2, col 8
```

```ents
func f() -> u32 {
  let größe: u32 = 1
  return größe
}
```

```errors
Line 2, col 9
```

```ents
func area(Width: u32, h: u32) -> u32 => Width * h
```

```errors
'Width' starts with an upper-case letter, so it names a type; a parameter's name starts with a lower-case letter: write 'width'
```

<!-- spec:end -->

### 1.3 Type Identifiers

A type name starts with an uppercase ASCII letter `A`–`Z` and goes on as a name does: `Point`, `Vec3`, `My-Type`, `Pair_2`. Every type a program declares is named this way, and so is every variant of an enum (`Red`, [2.9](#29-enum-types-algebraic-data-types)), which keeps them apart from the primitive types (`i32`, `f64`, …) and from names. Each capitalised name is declared once in its module, whatever it names ([How variants are named](#how-variants-are-named)):

<!-- spec:begin compile -->

```ents
type point = (x: f32, y: f32)
```

```errors
Line 1, col 6
```

<!-- spec:end -->

The case alone tells the parser whether a word is a type or a name, without looking for a declaration: in `let point = Point(1.0, 2.0)`, `point` is a variable and `Point(…)` builds a `Point`. A capitalised name alone in an expression is a unit variant (`let c = Red`) or, where a type is wanted (an argument for a comptime type parameter, a method call's receiver), a type's name. Anywhere else a type's name is one error, and what it is used for says nothing more (`&Point`, a global's initializer, an element of `data`, a `def` and each use of it, a range bound): a struct's or another type's name is `'Point' is a type; a type can only be passed for a comptime parameter`, an enum's is `'Color' is an enum: a value of it is one of its variants (Red or Grey)` ([2.9](#29-enum-types-algebraic-data-types)), and a generic type's is `'Vec' is a generic type: write Vec(T)` ([8.5](#85-generic-types)).

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)
enum Color { Red, Grey(b: u8) }
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)

global origin: Point = Point
data corners = [Point]
def unit = Point

func a() -> u32 { let p = Point
  return 0 }
func b() -> *Point => &Point
func c(ps: []Point) -> []Point => ps[Point..]
func d() -> u32 { let k = Color
  return 0 }
func e() -> u32 { let v = Vec
  return 0 }
```

```errors
'Point' is a type; a type can only be passed for a comptime parameter
'Point' is a type; a type can only be passed for a comptime parameter
'Point' is a type; a type can only be passed for a comptime parameter
'Point' is a type; a type can only be passed for a comptime parameter
'Point' is a type; a type can only be passed for a comptime parameter
'Point' is a type; a type can only be passed for a comptime parameter
'Color' is an enum: a value of it is one of its variants (Red or Grey)
'Vec' is a generic type: write Vec(T)
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

func distance2(a: Point, b: Point) -> f32 {
  let dx = a.x - b.x
  let dy = a.y - b.y
  return dx * dx + dy * dy
}

test "Point is a type, point a variable" {
  let point = Point(1.0, 2.0)
  assert distance2(point, Point(4.0, 6.0)) == 25.0
}
```

<!-- spec:end -->

A type can be named anywhere in its module, above its declaration as well as below it: in another type, a signature, a global's or a `data`'s type and initializer. The types of a module are resolved before anything else in it, so names that lead to one another resolve in whatever order they are declared.

<!-- spec:begin compile -->

```ents
global origin: Pair = (1, 2)
data corners: *[2]Pair = [(3, 4), (5, 6)]
type Pair = (first: Coord, second: Coord)
type Coord = Size
type Size = u32

export func far() -> Size => origin.first + origin.second + corners[1].second
```

<!-- spec:end -->

The type parameters of a generic function are type identifiers too: in `func larger(comptime T: ord, a: T, b: T)`, `T` is a type inside the function (see [8. Generics](#8-generics)).

### 1.4 Reserved Keywords

A reserved word cannot name a variable, parameter, function or field. For example, `let to = 5` gives the error `'to' is a keyword: choose another name`, and so do a named argument, `copy(to: x)`, and an import, `import "env" (func to(x: u32))`.

| Kind | Keywords |
|------|----------|
| Control flow | `if` `elif` `else` `while` `for` `in` `loop` `do` `break` `continue` `return` `when` `defer` |
| Declarations | `func` `inline` `let` `global` `def` `data` `type` `enum` `extern` `import` `export` `memory` `comptime` |
| Removed, still reserved | `match` `set` |
| Values and operators | `true` `false` `mut` `as` `to` `asbits` `within` `sizeof` |

A keyword is a whole word: followed by a letter, a digit or `_` it is part of a longer name (`iffy`, `format`, `memory_size`). A name holds no `-`: `memory-size` is the keyword `memory`, a minus and `size`, a syntax error. `enum` declares an enum type ([2.9](#29-enum-types-algebraic-data-types)), and `extern` gives a struct C's layout in memory ([C Layout](#c-layout-extern)).

`match` and `set` were part of the language and were removed. They stay reserved, and the parser points from either to what replaces it: an `if` chain, with `if let` and `elif let` for an enum ([6.3](#63-if-let-bindings)), and an assignment through a pattern ([4.5](#assigning-several-variables)).

<!-- spec:begin compile -->

```ents
func f(a: u32, b: u32) -> u32 {
  set a, b = (b, a)
  return a
}
```

```errors
set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v
```

```ents
func f(k: u32) -> u32 => match k {
  0 => 1
  _ => 2
}
```

```errors
match was removed: write if, elif and else, and take an enum apart with if let and elif let, if let Rgb(r, g, b) = c { ... } elif let Grey(v) = c { ... }
```

<!-- spec:end -->

Two words have a meaning only where they stand, and are names everywhere else: `assert` at the start of a statement, and `test` at the start of a declaration (a test block). Messages name the type of a constant that has no type yet `int(300)` or `float(1.5)` ([Comptime Literal Promotion](#comptime-literal-promotion)), but `int` and `float` are names, not keywords, and no type is written with them.

<!-- spec:begin compile -->

```ents
func pick(test: u32, int: u32) -> u32 => max(test, int)

test "test and int are names here" {
  let assert_count = pick(2, 5)
  assert assert_count == 5
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  let sizeof = 4
  return 1
}
```

```errors
Line 2, col 7
```

```ents
func total(data: []u8) -> u32 => data.len
```

```errors
'data' is a keyword: choose another name
```

```ents
func copy(at: u32) -> u32 => at
func f(x: u32) -> u32 => copy(to: x)
```

```errors
'to' is a keyword: choose another name
```

```ents
import "env" (func to(x: u32))
```

```errors
'to' is a keyword: choose another name
```

```ents
func f() -> u32 {
  let iffy: u32 = 1
  let memory_size: u32 = 2
  return iffy + memory_size
}

func g() -> u32 => memory-size()
```

```errors
Line 7, col 20
```

<!-- spec:end -->

### 1.5 Literals

A number starts with a [literal type](#33-variables). Its operands and the place it goes to determine how it is represented. The last column gives the defaults.

| Literal | Examples | With nothing to give it a type |
|---------|----------|--------------------------------|
| Integer | `42`, `0xFF`, `0b1010`, `-7` | `i32` |
| Float | `3.14`, `1.0e-9`, `-0.5` | `f64` |
| Boolean | `true`, `false` | `bool` |
| String | `"hi"`, `x"ff00"` | `*[N]u8`, a pointer to its N bytes |
| Codepoint | `'a'`, `'\n'`, `'é'` | an integer constant (`'a'` is 97) |
| Array | `[1, 2, 3]`, `[0:u8; 64]` | `[N]T`, a value in registers ([2.4](#24-fixed-arrays-value-type)) |
| Tuple, struct | `(1, 2.0)`, `(x: 1, y: 2)` | a tuple ([2.7](#27-tuple-types)); given for a struct type, that struct ([2.8](#28-struct-types)) |

`:T` after a literal gives it a type: `42:i64`, `255:u8`, `2.5:f32`, `[0:u8; 64]`. The value has to be one of that type, which is never a conversion: `300:u8` is `cannot assign int(300) to u8`, and `1.5:i32` is `cannot assign float(1.5) to i32`. An integer literal needs a cast to become a float, as in `1 to f64`, or write `1.0`. The same `:T` after any operand is a type annotation: `x:i64` widens an `i32` variable, and nothing narrows ([2.10](#210-type-conversions)). It binds as tightly as `as`, tighter than a prefix operator: `-x:i64` is `-(x:i64)`. The same literal `-5` occurs in `-5:u8` and `-5 as u8` ([Integer Literals](#integer-literals)). The annotation fails because -5 does not fit `u8`. The cast keeps the low byte and gives 251.

Directly after `(`, or after a `,` of a call's arguments or of a tuple or struct literal, a name followed by `:` names a field ([Struct Constructors](#struct-constructors)), and is no annotation: `clz(b:u32)` is read as an argument named `b`, which a call does not take (`'clz' takes positional arguments`), and `(b:u32, 1)` is a tuple whose field `b` would be the type `u32` (`'u32' is a type; a type can only be passed for a comptime parameter`). So is `(a:u16 + b)`, a struct of one field, not a sum widened to `u16`. There, put the name in parentheses, `clz((b):u32)`, `((a):u16 + b) * 2`, or cast it, `clz(b as u32)`, `(a as u16 + b) * 2`. Anything but a bare name takes the annotation directly, also right after `(` or `,`: `f(5:i64)`, `t.0:u32`, `ctz(x):u32 * 8`, and `(c.r:u32 * 299 + c.g:u32 * 587) / 1000`, where `c.r` is a member, not a name. So does a name that does not follow `(` or `,`: `a:u16 + b` is the widened sum.

A constructor call, `Point(1.0, 2.0)`, makes the struct value that the tuple literal `(1.0, 2.0)` makes where a `Point` is wanted, and it goes wherever that tuple literal goes: after `&` (`&Point(1.0, 2.0)` is a `*Point`), after `mut` (`mut Point(1.0, 2.0)` for a `*mut Point`, and `data origin = mut Point(1.0, 2.0)`, a `*mut Point`), and as the whole value of a `data` (`data origin = Point(1.0, 2.0)`, a `*Point`, [3.2](#32-data-declarations-data)). So it names its type where the tuple literal needs the type written. `mut` before any other call is an error (`mut goes before a literal (an array, a string, a tuple or a constructor), not before f(1)`).

<!-- spec:begin compile -->

```ents
func lz(b: u8) -> u32 => clz((b):u32) - 24       // the leading zeros of a byte
func tag(t: (u8, u8)) -> u32 => t.0:u32 * 256 + t.1
func mean(a: u8, b: u8) -> u16 => ((a):u16 + b) / 2

test "an annotation on a name in an argument list is in parentheses" {
  assert lz(1) == 7
  assert tag(('o', 'k')) == 28523
  assert mean(200, 100) == 150
}
```

```ents
func lz(b: u8) -> u32 => clz(b:u32) - 24
```

```errors
'clz' takes positional arguments
```

<!-- spec:end -->

#### Integer Literals

An integer literal is decimal, or has a prefix that names its radix:

| Form | Radix | Digits | Example |
|------|-------|--------|---------|
| `123` | 10 | `0`–`9` | `42` |
| `0x` | 16 | `0`–`9`, `a`–`f`, `A`–`F` | `0xFF` is 255 |
| `0b` | 2 | `0`, `1` | `0b1010` is 10 |

- The prefixes are lowercase: `0X1F` is `0X1F is no number: a number is digits, and a name cannot start with one`. There is no other: dozenal literals were removed, and `0d1a` is `0d1a is no number: dozenal literals (0d) were removed: write the number in decimal or hex`.
- Leading zeros change nothing: `007` is the decimal 7.
- There are no digit separators: `1_000` is `1_000 is no number: a number is digits, and a name cannot start with one`.
- Each digit is one of its radix: `0b102` is `0b102 is no number: a binary literal is 0b and digits 0 and 1`, and `0x1g` is `0x1g is no number: a hex literal is 0x and digits 0 to 9 and a to f`. A number never ends early: where a letter, a digit or `_` follows what would be one, all of it is one malformed number (`12a` too), never a number followed by a name.
- Where an operand starts (at the start of an expression, or after an operator, `(`, `[`, `,` or `=>`), a `-` directly before a number literal is part of the literal, with or without a space. For example, `-0x10` is the constant -16, `n * -1` multiplies by the constant -1, and `-2147483648` and `- 2147483648` are `i32` constants, not the negation of a number too large for one. After an operand, `-` is subtraction, also with no space before the number: `n -1` is `n - 1`, and `n - -1` subtracts the constant -1. Directly after a name it is subtraction too, since a name has no `-` ([1.2](#12-identifiers)): `n-1` is `n - 1`.
- A following annotation or conversion takes the signed literal. For example, `-1 as u32` converts -1 to 4294967295. Before a name or parentheses, `-` negates the result of the conversion ([Explicit Casts](#explicit-casts)).
- A literal is a number, not a bit pattern: `0xFFFFFFFF` is 4294967295, which a `u32` holds and an `i32` does not (for the `i32` with those bits, write `-1`, or `(0xFFFFFFFF:u32) as i32`).

An integer literal must fit the concrete type it meets ([3.3](#33-variables)). Where nothing gives it one, the default is `i32`. Write a type for a larger integer, as in `2147483648:i64` or `let x: u128 = 18446744073709551616`. An integer becomes an `i32.const` or `i64.const` in WebAssembly, or several `i64` values for the wide types of [2.2](#22-primitive-types).

<!-- spec:begin compile -->

```ents
def mask = 0xFF:u32

func width(comptime T: type, x: T) -> u32 => sizeof(T) * 8

test "integer literals" {
  assert 42 == 0x2A
  assert 0b1010 == 10
  assert 007 == 7
  assert -0x10 == -16
  assert (0x1234 & mask) == 0x34
  let n = 5
  assert n -1 == 4                  // after an operand, - subtracts
  assert n - -1 == 6
}

test "larger integers take a written type" {
  let small = 2147483647
  let big: i64 = 2147483648
  let bits: i64 = 0xFFFFFFFF
  assert width(small) == 32
  assert width(big) == 64
  assert width(bits) == 64
}
```

```ents
func dozen() -> u32 => 0d12
```

```errors
0d12 is no number: dozenal literals (0d) were removed: write the number in decimal or hex
```

```ents
func bits() -> u32 => 0b102
```

```errors
0b102 is no number: a binary literal is 0b and digits 0 and 1
```

```ents
func rgb() -> u32 => 0x1g
```

```errors
0x1g is no number: a hex literal is 0x and digits 0 to 9 and a to f
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  let a: u8 = 300
  let b = 1.5:i32
  let c: i32 = 0xFFFFFFFF
  return 0
}
```

```errors
cannot assign int(300) to u8
cannot assign float(1.5) to i32
4294967295 doesn't fit i32
```

```ents
def million = 1_000_000
```

```errors
1_000_000 is no number: a number is digits, and a name cannot start with one
```

```ents
def big = 1e10
```

```errors
1e10 is no number: a float has digits on both sides of its point: write 1.0e10
```

<!-- spec:end -->

#### Float Literals

A float literal is digits, a point, digits, and an optional exponent: `e` or `E`, an optional sign, and digits. Both sides of the point need a digit: `3.14`, `0.5`, `1.0`, `1.5e3`, `6.022E23`, `2.5e-10`.

- `1.`, `.5` and `1e10` are not floats: write `1.0`, `0.5` and `1.0e10` (`1e10 is no number: a float has digits on both sides of its point: write 1.0e10`).
- There are no hexadecimal floats or literals for infinity or NaN.
- A `-` before the literal is part of it, as for integers, so `-0.0` is negative zero.

A float constant takes the float type of the operand beside it or of the place it is given to, and is an `f64` where nothing gives it one: `let z = 1.3` is an `f64` variable, whatever it is used as later ([3.3](#33-variables)), and `let z: f32 = 1.3` an `f32` one. Once a value has a type, it is that type: an `f64` variable is no `f32`. A decimal fraction has no exact binary value, so a float literal is rounded to its type, and `0.1:f32` is the `f32` nearest 0.1. Integer literals and float literals have different kinds ([3.3](#33-variables)). A float becomes an `f64.const` or `f32.const`.

<!-- spec:begin compile -->

```ents
func half(x: f64) -> f64 => x * 0.5
func third(x: f32) -> f32 => x / 3.0

test "float literals" {
  assert half(3.0) == 1.5
  assert 1.5e3 == 1500.0
  assert 2.5E-1 == 0.25
  assert third(1.5) == 0.5
  let one: f64 = 1.0
  assert one == 1.0
  assert copysign(1.0, -0.0) == -1.0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f() -> f32 {
  let z: f64 = 1.3
  return z
}
```

```errors
cannot assign f64 to f32
```

```ents
func one() -> f64 => 1.
```

```errors
Line 1, col 24
```

<!-- spec:end -->

#### Boolean Literals

`true` and `false` are the two values of `bool`, and its only literals. A bool is not a number: an integer is no condition (`if n` is `condition must be bool, not i32`; compare, `if n != 0`), a bool takes no arithmetic (`'+' cannot be applied to bool: cast it to an integer first`), and nothing becomes a bool by a cast (`cannot cast i32 to bool: compare it instead (x != 0)`). `b as u32` is 1 for `true` and 0 for `false`. In WebAssembly a bool is an `i32` holding 0 or 1, and in memory it is one byte.

<!-- spec:begin compile -->

```ents
data flags = [true, false, true]

func count(bits: []bool) -> (total: u32) {
  total = 0
  for b in bits {
    total += b as u32
  }
}

test "bools" {
  assert count(flags) == 2
  assert sizeof(bool) == 1
  assert true != false
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f(n: i32) -> bool {
  if n {
    return true
  }
  let b: bool = 1
  return n as bool
}
```

```errors
condition must be bool, not i32
cannot assign int(1) to bool
cannot cast i32 to bool: compare it instead (n != 0)
```

<!-- spec:end -->

#### String Literals

A string is written in double quotes and holds UTF-8 text: `"hello"`, `"héllo"` (six bytes: `é` is two). A line break inside the quotes is part of the string. A backslash starts an escape, and these are all of them:

| Escape | Bytes |
|--------|-------|
| `\n` `\t` `\r` | line feed (10), tab (9), carriage return (13) |
| `\\` `\"` `\'` | a backslash, a double quote, a single quote (`"don't"` needs no escape) |
| `\xHH` | the one byte `HH`, two hex digits in either case: `"\xE9"` is one byte, which need not be valid UTF-8 |

Any other character after a backslash is a syntax error, `\0` among them: a zero byte is `\x00`. A string may hold one. As a `*[!]u8` it still ends at its first zero, so `"ab\x00cd"` there has `cstr_len` 2, while as the `*[5]u8` it is by itself it has `.len` 5. A character outside ASCII is written as itself, or as its UTF-8 bytes, `\xHH` each: `"é"` is `"\xC3\xA9"`.

A hex string, `x"…"` (double quotes only), writes bytes rather than text: it holds hex digits, two to a byte, either case, with whitespace allowed between bytes: `x"9d61 b19d"` is the four bytes 0x9D, 0x61, 0xB1, 0x9D. Between the quotes stand only hex digits and whitespace: an odd number of digits, a byte's two digits split by whitespace (`x"a bc"`) and a comment (`x"de /* note */ ad"`) are each a syntax error at the literal, `x"abc" is no hex string`, wherever it is written.

A string is bytes in memory: the compiler lays them out in the data section ([9.0](#90-data-layout)) when it builds the module, and the string's value is their address. A string is constant: nothing writes it, and equal strings may share their bytes. With nothing to give it a type (`let s = "abc"`, the source of `buf[0..3] = "abc"`, a branch of an untyped `if`), a string is a `*[N]u8`, a pointer to its N bytes, whose `.len` is N. It converts to the pointer and slice types of bytes: a `[]u8` (its address and length), a `[*]u8`, and a `*[!]u8`, for which it is laid out with a zero byte after it ([2.5](#25-pointer-types)). `data s = mut "abc"` is a `*mut [3]u8`, a writable copy of its own ([The `mut` Keyword on Literals](#the-mut-keyword-on-literals)).

<!-- spec:begin compile -->

```ents
data hello = "Hello"
data key = x"9d61 b19d"
data cut: *[!]u8 = "ab\x00cd"

func count(s: []u8, c: u8) -> (found: u32) {
  found = 0
  for b in s {
    if b == c { found += 1 }
  }
}

test "strings" {
  assert hello.len == 5
  assert key.len == 4 && key[0] == 0x9D
  assert "é".len == 2
  assert "\xE9".len == 1
  assert "é"[1] == 0xA9 && "\xC3\xA9"[1] == 0xA9
  assert "ab\x00cd".len == 5 && cstr_len(cut) == 2
  assert count("a\tb\tc", '\t') == 2
  assert count("two
lines", '\n') == 1
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

A hex string that holds anything else is refused where it is written, in `data` and in a function alike:

```ents
data h = x"de /* note */ ad"
```

```errors
x"de /* note */ ad" is no hex string
```

```ents
export func f() -> u32 {
  let k = x"abc"
  return k.len
}
```

```errors
x"abc" is no hex string
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
data nul = "a\0b"
```

```errors
Line 1, col 15
```

<!-- spec:end -->

A slice counts elements, so a string is only a slice of one-byte elements: `"abc"` for a `[]u32` is a compile error, as three bytes are not three `u32`s. Write the elements as an array literal (`[1, 2, 3]`).

Laid out for a pointer to ranged bytes, `*[3]u8#16`, or a slice of them, each byte has to be below the bound, as each element of an array literal must be (`[97]` there is `cannot assign int(97) to u8#4`): `"a"` for a `*[1]u8#4` is `byte 0 value 0x61 exceeds u8#4 range`.

<!-- spec:begin compile -->

```ents
data codes: *[1]u8#4 = "a"
data low: *[2]u8#4 = x"0103"       // OK: both bytes are below 4

func count(s: []u8#4) -> u32 => s.len
func pick() -> u32 => count("z")
```

```errors
byte 0 value 0x61 exceeds u8#4 range
byte 0 value 0x7a exceeds u8#4 range
```

<!-- spec:end -->

**A string is never bools.** A `bool` is 0 or 1, and a string's bytes are any byte, so a string is refused wherever bool elements are wanted: for a `[]bool`, a `*[N]bool`, an element of an array of them (`*[4]bool = ["ab"; 2]`), and a struct, a tuple or an enum's payload holding a bool laid out from one. The error says to write the bools as an array literal:

<!-- spec:begin compile -->

```ents
data flags: *[2]bool = [true, false]           // OK

data a: []bool = "abc"
data b: *[4]bool = ["ab"; 2]
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

<!-- spec:end -->

**A string is never enum values** either, for the same reason: an enum's tag names one of its variants, and a byte of a string may name none. A string for a `*[N]E`, a `[]E`, or anything holding an enum by value (a struct's field, a payload, a nested array) is refused, and the error says to write the variants:

<!-- spec:begin compile -->

```ents
enum Dir { North, East, South, West }

data path: *[3]Dir = [North, East, East]       // OK
data bad: *[2]Dir = "ab"
```

```errors
cannot use a string literal as Dir values — an enum's tag names a variant, and a string's bytes are any byte; write the variants as an array literal ([North, East])
```

<!-- spec:end -->

A string's bytes fill plain integer elements only (and fixed-width numbers in structs of them): never an address (a pointer or slice field), nor an `extern` struct with padding, whose padding is zeros ([C Layout](#c-layout-extern)).

A string is never a character: next to a number, given for one or matched against one it is an error, which shows how the character is written (`'==' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')`).

#### Codepoint Literals

Single quotes hold one codepoint, not a string. The character between them is one codepoint (a Unicode scalar value, never a byte of its UTF-8 encoding), and it is exactly the integer literal of its value, as if the number were written in its place. The escapes are a string's, with `\xHH` the codepoint `HH`, and a double quote needs no escape (`'"'` is 34).

It is the value itself, as a parenthesised value is (`'a'` is `(97)`, which is `97`), so it compares, computes, assigns and passes as its number does. It has the type of where it is used, and has to fit it as that number would: `'é'` is 233, which a `u8` holds, and `'ā'` is 257, which a `u8` does not (`cannot assign int(257) to u8`). So `'é'` is not the bytes `é` has in UTF-8 text: to find it there, look for the string `"é"`, two bytes.

<!-- spec:begin compile -->

```ents
def newline = '\n'

func is_lower(c: u8) -> bool => c >= 'a' && c <= 'z'
func digit(c: u8) -> u8 => c - '0'
func vowel(c: u8) -> bool => c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u'

test "a codepoint is its number" {
  assert 'a' == 97
  assert 'é' == 233
  assert '\x7F' == 127
  assert '😀' == 128512
  assert newline == 10
  assert is_lower('q') && !is_lower('Q')
  assert digit('7') == 7
  assert vowel('e')
}
```

<!-- spec:end -->

A single-quoted literal is one codepoint: several characters between single quotes are an error (`'ok' holds 2 characters: ...`). Several codepoints are written as what they are used as: the string `"ok"` for bytes in memory, the array `[111, 107]` or the tuple `('o', 'k')` for values in registers, and a tag of four bytes as the number they make, `0x46464952` for `RIFF` read as a little-endian `u32`.

<!-- spec:begin compile -->

```ents
type Tag = (u8, u8, u8, u8)

def riff = 0x46464952:u32                      // "RIFF", read as a little-endian u32

func is_riff(t: Tag) -> bool => t.0 == 'R' && t.1 == 'I' && t.2 == 'F' && t.3 == 'F'
func word(p: *[4]u8) -> u32 => p.u32[0]

test "several codepoints are written as what they are used as" {
  let (x, y) = ('o', 'k')
  assert x == 111 && y == 107
  assert is_riff(('R', 'I', 'F', 'F'))
  assert word("RIFF") == riff
}
```

```ents
func pair() -> u32 => 'ok'
```

```errors
'ok' holds 2 characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each
```

<!-- spec:end -->

A single-quoted literal is never a string, nor an address: where a pointer or a slice is wanted it is an error that shows the string. `''` holds no codepoint and is an error.

<!-- spec:begin compile -->

```ents
func is_a(c: u8) -> bool => c == "a"
func name() -> []u8 => 'h'
func big() -> u8 => 'ā'
```

```errors
'==' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
cannot assign 'h' to []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
cannot assign int(257) to u8
```

```ents
func blank() -> u8 => ''
```

```errors
'' holds no character
```

<!-- spec:end -->

#### Array Literals

An array literal lists its elements, `[a, b, c]` (a trailing comma is allowed), or repeats one, `[v; n]`:

- Elements agree as operands do ([3.3](#33-variables)). `[1.0, 2.5]` defaults to `[2]f64`, and `[1:u8, 3]` has element type `u8`. Both `[1:u8, 300]` and `[1:u8, 2:i8]` are errors. Write `[1:u16, 300]` and `[1:i16, 2:i8]`.
- In `[v; n]` the count `n` is a compile-time integer: a literal, a `def`, a comptime value parameter, or arithmetic on these, computed as a length is ([2.4](#24-fixed-arrays-value-type)). A count known only at run time is `repeat count must be a compile-time integer`, and a negative one `repeat count cannot be negative`. `v` is evaluated once for each element: `[f(); 3]` calls `f` three times.
- `[]` has no element to take a type from, so it needs one given: `let e: []u8 = []` is an empty slice of real memory, an address with the length 0, which is not none, also as a `?[]u8` ([Optional Types](#optional-types)), and `let x = []` is `cannot infer element type of empty array literal`. It has nothing to write, so it is the empty slice for a mutable slice too, anywhere: `let e: []mut i32 = []`. Given for a `[0]T` value it is the empty array, which takes no register and lays nothing out: in a `let`, as an argument, as a returned value and as a global's value.
- A string is an array literal of bytes, which is always in memory: `"hi"` is `[0x68, 0x69]` laid out as a `*[2]u8`.

With nothing to give it a type, an array literal is a value: `[N]T` in N registers, copied when it is assigned or passed ([2.4](#24-fixed-arrays-value-type)). Written `&` or `mut` before it (or as a `data` value) it is laid out in memory instead, as the next section tells, and its count has to be the one wanted: an array literal given for a `*[N]T` has N elements, and each row of a `*[N][M]T` or a `[][M]T` has M, as does each literal an element of a `*[N]*[M]T` points at: `cannot assign 2 elements to *[3]i32`. Behind a pointer, a string is the bytes of all the elements: `"abcd"` is a `*[4]u8` or a `*[2]u16`, but not a `*[8]u8` (`cannot assign a string of 4 bytes to *[8]u8`) or the rows of a table.

<!-- spec:begin compile -->

```ents
def n = 4

func sum(xs: []i32) -> (total: i32) {
  total = 0
  for x in xs {
    total += x
  }
}

test "array literals" {
  let v = [1, 2, 3]
  assert v[2] == 3 && v.len == 3
  assert sum(&[1, 2, 3]) == 6
  let zeros = [0:u8; n * 2]
  assert zeros.len == 8
  let mixed = [1.0, 2.5]
  assert mixed[0] == 1.0
  let empty: []i32 = &[]
  assert sum(empty) == 0
  let maybe: ?[]i32 = &[]
  assert maybe != none               // an empty slice, not none
}

func count(x: [0]u8) -> u32 => x.len + 1
func nil() -> [0]u8 => []
global nothing: [0]u8 = []

test "[] for a [0]T is the empty array" {
  let z: [0]u8 = []
  assert count([]) == 1
  assert count(nil()) == 1
  assert z.len + nothing.len == 0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func sum(xs: []i32) -> i32 => 0

func f(k: u32) -> i32 {
  let v = [1, 2, 3]
  let e = []
  let r = [0:u8; k]
  return sum(v)
}
```

```errors
cannot infer element type of empty array literal
repeat count must be a compile-time integer
argument 1: cannot assign [3]i32 to []i32
```

<!-- spec:end -->

#### Literals in Memory

Nothing is laid out in memory unless the source says so. A literal is laid out in three cases:

- a string, always;
- any literal after `&`, a constructor among them ([4.7](#element-addresses-and-writes)): `&[1, 2, 3]` for a `[]u32` or a `*[3]u32`, `&["Hi ", name]` for a `[][]u8`, `&0:u32` for a `*u32`, `&(1, 2)` or `&Point(1, 2)` for a `*Point`. Each is a constant cell;
- the value of a `data` declaration ([3.2](#32-data-declarations-data)), the one place a literal is written `mut` to be a writable cell ([The `mut` Keyword on Literals](#the-mut-keyword-on-literals)).

What is inside a literal that is laid out is laid out with it where its type is a pointer or a slice: what the elements of an array of pointers point at, the elements of a slice of slices, a slice field of a struct. An array literal anywhere else where a pointer or a slice is wanted is an error that shows it written with `&`: `sum([1, 2, 3])`, for `sum(xs: []u32)`, is ``a literal is laid out in memory only where written so: write `&[1, 2, 3]` for a []u32``. So is a tuple or a constructor where a pointer to its struct is wanted: `(1, 2)` for a `*Point` is ``cannot assign (int(1), int(2)) to *Point: write `&(1, 2)` to lay it out in memory``. The empty literal `[]` is the exception: given for a slice it is the empty slice, with nothing to lay out. A number where a pointer is wanted is refused, never laid out: only an explicit cast makes an address of one ([An address from a number](#25-pointer-types)).

<!-- spec:begin compile -->

```ents
type Point = (x: u32, y: u32)

func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs {
    total += x
  }
}
func norm(p: *Point) -> u32 => p.x + p.y

test "a literal is laid out where & says so" {
  assert sum(&[1, 2, 3]) == 6
  assert sum([]) == 0
  assert norm(&(1, 2)) == 3
  assert norm(&Point(3, 4)) == 7
}
```

```ents
type Point = (x: u32, y: u32)

func sum(xs: []u32) -> u32 => xs.len
func norm(p: *Point) -> u32 => p.x
func f() -> u32 => sum([1, 2, 3]) + norm((1, 2)) + norm(Point(3, 4))
```

```errors
argument 1: a literal is laid out in memory only where written so: write `&[1, 2, 3]` for a []u32
argument 1: cannot assign (int(1), int(2)) to *Point: write `&(1, 2)` to lay it out in memory
argument 1: cannot assign Point to *Point: write `&Point(3, 4)` to lay it out in memory
```

<!-- spec:end -->

A literal laid out in a function is one cell for its place in the source, in the data section. The compiler writes its constant parts there once, when it builds the module, and never again; the parts known only at run time (`&[x, 2]`) are stored into the cell each time the literal is evaluated, in the order written. A tuple or struct literal is the same, written with a constructor too, also beside an enum field, and so is an array or a repeat inside one: `&(x, 0:u32)` stores `x` each time, and its `0` was written when the module was built; `&(items: [next(), 0:u32], tag: 0:u32)` calls `next` and stores its result each time, and nothing else. A literal laid out in a cell of its own inside one, where a pointer or a slice is wanted (`&(x, &(x, 0:u32))`), is a constant part too: its address was written when the module was built, and only its own run-time parts are stored. Nothing is allocated when the function runs, and so:

- A cell outlives the call: a pointer to it can be returned and kept.
- A pointer kept from an earlier evaluation sees the values of the later one: the next evaluation, the next call and a recursive call all store into the same cell, like a `static` in C.

A literal with run-time parts is a cell of its own, never shared with another literal; equal constant literals may share theirs: two `&[1, 2, 3]` may be one address.

<!-- spec:begin compile -->

```ents
func pair(x: u32) -> *[2]u32 => &[x, x * 2]

global calls: u32 = 0

func next() -> u32 {
  calls += 1
  return calls
}

type Bag = (items: [2]u32, tag: u32)

func bag() -> *Bag => &(items: [next(), 0:u32], tag: 7:u32)   // next() each time

func lengths(x: u32) -> u32 {
  let c: *(s: []u32, n: u32) = &(s: &[1:u32, 2], n: 9)        // the slice's length is laid out too
  let d: *(s: []u32, n: u32) = &(s: &[x, 2, 3], n: 9)
  return c.s.len * 10 + d.s.len
}

func listed(x: u32) -> u32 {
  let c = &(ps: [&(x, 1:u32), &(x, 2:u32)], n: x)
  return c.ps[0].0 + c.ps[1].1
}

func deep(x: u32) -> u32 {                      // each cell stores its x once
  let p = &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, &(x, 0:u32))))))))))))))))))
  return p.1.*.1.*.0
}

test "a literal in memory is one cell for its place in the source" {
  let a = pair(1)
  let b = pair(5)
  assert b[1] == 10
  assert a[1] == 10                             // the same cell, stored again
  let first = bag()
  assert first.items[0] == 1 && first.tag == 7
  assert bag().items[0] == 2 && first.items[0] == 2
  assert deep(3) == 3
  assert listed(3) == 5
  assert lengths(1) == 23
}
```

<!-- spec:end -->

A literal laid out apart from the one it is in, an element of a slice of slices (`[][]i32`), what an element of an array of pointers points at (`*[2]*[3]i32 = [[1, 2, 3], [4, 5, 6]]`, `*[2][*]u8 = ["ab", "cd"]`: each element is the address of its literal), is laid out when the program is compiled, so its values must be constants: `let t: [][]i32 = &[[a, 2], [3]]` is an error (`an element of [][]i32 is laid out at compile time: its values must be constants`). An element that is a value and not a literal (a variable, a call's result) is a run-time part of the one cell: `&[decimal(n), "!"]` given for a `[][]u8` is a cell of two slices, the first stored each time the literal is evaluated and the second a constant string's address and length.

#### The `mut` Keyword on Literals

A literal is constant. **Only `data` declares a writable cell** ([3.2](#32-data-declarations-data)): its literal is written with `mut`, `data buf = mut [0:u8; 1024]`, and `mut` before a literal is written nowhere else, neither in a function, nor in a global's value, nor in a test's statements. Memory a function writes is a `data` cell, one for the whole program and kept from call to call, or memory it allocates (the library's `stack`, [13.4](#134-stack-a-bump-allocator)). So what a literal in a function lays out is always constant, and `mut` there is an error that says what to write instead: `let a = mut [1, 2]` in a function is ``` `mut [1, 2]` would be a writable cell, which only `data` declares: declare `data name = mut [1, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it ```. Where the literal holds values known only at run time (`mut (x, 2)`), no `data` can hold it as written, and the error says to ``declare a `data` cell, store the values into it and use its name``. What is suggested is what was wanted: where a `data` of the literal alone would have another type, the type is written, `data name: *mut u32 = mut 1:u16`.

Where a mutable pointer or slice is wanted, a literal without `mut` is an error. In a data's value the fix is the keyword: `data s: []mut i32 = [20, 8]` is ``a literal is constant: write `mut [20, 8]` for a []mut i32``; the same goes for an element of a slice of mutable slices (`data q: *[2][]mut u8 = [mut "ab", mut "cd"]`), the literal of a `*mut [N][M]T` and a list of slices for a `[]mut []u8`. Elsewhere the fix is a cell: `let buf: []mut u8 = [0:u8; 20]` in a function, an argument `"abc"` for a `[]mut u8` parameter and a receiver `"ab".fill()` are ``a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut [0:u8; 20]`, and use its name, or allocate the memory (lib/stack.ents)`` (an argument's error starts with `argument 1: `, a receiver's with `receiver: `). `mut "abc".fill()` would be `mut` of the call, and is a syntax error that says so. The empty literal `[]` has nothing to write, so it is the empty slice for a `[]mut T` as for a `[]T`, anywhere; the empty string `""` for one is ``a literal is constant: write `[]` for an empty []mut u8``. Only where a mutable pointer or slice is wanted: the fallback of `??` is given for what the whole is given for ([4.7](#the--operator)), so in `println(digits[i..] ?? "")`, with `digits` a `*mut [24]u8` and `println` taking a `[]u8`, `""` is fine.

In a data's value, `mut` makes the literal writable and its own, shared with no other literal: what it lays out apart too, what the elements of an array of pointers point at (`data t: *mut [2]*mut [3]i32 = mut [[0; 3]; 2]` is two rows of zeros of their own), the elements of a slice of slices (`mut [[1, 2], [1, 2]]` for a `[][]mut u8`) and the slice fields of its structs. `mut` goes before a literal: a number, a string, an array or a tuple, a tuple given for a struct among them, and a constructor, which is a tuple literal too: `data spot = mut Point(1, 2)` is `data spot: *mut Point = mut (1, 2)`. Before another call it is an error (`mut goes before a literal (an array, a string, a tuple or a constructor), not before f(1)`), and before anything else a syntax error.

`&` before a literal lays it out as a constant cell, for every literal: a number, a tuple, a constructor, an array or a string. A string is always in memory, and `&"abc"` is the `*[3]u8` that `"abc"` is, wherever it is given. `&[1, 2, 3]` is a `*[3]i32`, `&(1.0, 2.0)` a `*(f64, f64)`, `&Point(1, 2)` a `*Point` and `&0:u32` a `*u32`: writing through any of them is refused like a write through any const pointer (`cannot write through const pointer`). In a data's value, a part given for a pointer is laid out apart, and the part is its address: `data ps: *[2]*mut u32 = [mut 5, mut 6]` holds the addresses of two writable cells. `&mut` before such a part is no spelling of its own: ``drop the &: `mut (1, 2)` is a writable cell of its own already``.

A data's value is laid out, so `data x = mut 5` is a cell, a `*mut i32`. A number written for a pointer without `mut` is refused, since only an explicit cast makes an address of a number ([An address from a number](#25-pointer-types)): `bump(n)` passes the cell `data n = mut 5`, and `bump(5 as *mut u32)` the address 5.

| Written | With nothing to give it a type |
|---------|--------------------------------|
| `5` | `i32`: a value in a register |
| `&5` | `*i32`: a constant cell in the data section, maybe shared with an equal one |
| `(1.0, 2.0)` | `(f64, f64)`: two registers |
| `&(1.0, 2.0)` | `*(f64, f64)` |
| `[1, 2, 3]` | `[3]i32`: three registers |
| `&[1, 2, 3]` | `*[3]i32` |
| `"hello"`, `&"hello"` | `*[5]u8`: constant bytes in the data section, maybe shared with an equal string |
| `data q = mut [1, 2, 3]` | `q` is a `*mut [3]i32`: a writable cell of its own |
| `data s = mut "hello"` | `s` is a `*mut [5]u8`: a writable copy of its own |
| `data n = mut 5` | `n` is a `*mut i32` |
| `mut` anywhere else | an error: only `data` declares a writable cell |

<!-- spec:begin compile -->

```ents
func fill(buf: []mut u8, v: u8) -> u32 {
  buf[..] = v
  return buf.len
}

func bump(p: *mut [2]i32) -> i32 {
  p[0] += 1
  return p[0]
}

func twice(p: *mut u32) -> u32 {
  p.* *= 2
  return p.*
}

data buf = mut [0:u8; 4]
data s = mut "abc"
data pair = mut [1, 2]
data cell = mut 5:u32

test "mut on the literals of data, & on others" {
  assert fill(buf, 7) == 4
  assert fill([], 7) == 0
  s[0] = 'A'
  assert s[0] == 'A'
  assert bump(pair) == 2
  assert bump(pair) == 3                        // one cell, kept
  assert twice(cell) == 10
  let a = &[1, 2, 3]
  let b = &[1, 2, 3]
  assert a[1] == b[1]
}
```

<!-- spec:end -->

A constructor goes where a tuple literal goes, and `&` before a string is the string:

<!-- spec:begin compile -->

```ents
type Point = (x: u32, y: u32)

data origin = Point(0, 0)              // *Point
data spot = mut Point(y: 2, x: 1)      // *mut Point
data corner = mut Point(5, 6):Point    // a type written after it changes nothing
data ps: *[2]*mut u32 = [mut 5, mut 6] // the addresses of two cells

func first(s: *[3]u8) -> u8 => s[0]
func at(x: u32) -> *Point => &Point(x, x + 1)

test "a constructor is a tuple literal" {
  spot.x += origin.y + 10
  assert spot.x == 11
  assert at(4).y == 5
  assert first(&"abc") == 'a'
  corner.y += 1
  assert corner.y == 7
  ps[1].* += 1
  assert ps[0].* == 5 && ps[1].* == 7
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func fill(buf: []mut u8) -> u32 => buf.len

data d: []mut u8 = [0:u8; 20]

func f(x: u8) -> u32 {
  let buf: []mut u8 = [0:u8; 20]
  let held: *mut [2]u8 = &[x, 1]
  return fill("abc") + "ab".fill() + fill("")
}
```

```errors
a literal is constant: write `mut [0:u8; 20]` for a []mut u8
a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut [0:u8; 20]`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a *mut [2]u8 is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)
argument 1: a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "abc"`, and use its name, or allocate the memory (lib/stack.ents)
receiver: a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "ab"`, and use its name, or allocate the memory (lib/stack.ents)
argument 1: a literal is constant: write `[]` for an empty []mut u8
```

<!-- spec:end -->

`mut` before a literal outside a data's value is an error, in a function, a global's value and a test's statements alike:

<!-- spec:begin compile -->

```ents
type Point = (x: u32, y: u32)

global g: *mut u32 = mut 1

func f(x: u32) -> u32 {
  let a = mut [1:u32, 2]
  let p = mut Point(x, 2)
  return a[0] + p.x
}

test "a test declares its cells with data" {
  data mine = mut 0:u32
  mine.* += 1
  let other = mut 0:u32
  let wide: *mut u32 = mut 1:u16
}
```

```errors
`mut 1` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut 1` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1:u32, 2]` would be a writable cell, which only `data` declares: declare `data name = mut [1:u32, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut Point(x, 2)` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 0:u32` would be a writable cell, which only `data` declares: declare `data name = mut 0:u32` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 1:u16` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut 1:u16` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

A literal after `&` is constant, as any literal is:

```ents
type Point = (x: u32, y: u32)

func bump(p: *mut u32) { p.* += 1 }

func f() {
  let n = &0:u32
  n.* = 1
  let p = &Point(1, 2)
  p.x = 3
  let a = &[1, 2]
  a[0] = 3
  bump(&5)
}
```

```errors
cannot write through const pointer
cannot write through const pointer
cannot write through const pointer
argument 1: a literal is constant, and a *mut u32 is writable: declare a cell, `data name: *mut u32 = mut 5`, and use its name, or allocate the memory (lib/stack.ents)
```

<!-- spec:end -->

#### Naming a Literal: `def` and `data`

Two declarations give a literal a name. `def` names a constant: an integer, a float, a bool or a codepoint, or a constant expression of them (`def page = 64 * 1024`). Each use of the name is the value itself, as if it were written there, so a `def` takes no memory and has no address, and an untyped one takes the type of each place it is used ([3.1](#31-definitions-def)). A tuple, an array or a string is not a `def`'s value: lay it out with `data`, or write a `def` for each part.

`data` lays a literal out in the data section and names its address, typed as tightly as the literal allows: `data table = [1:u64, 2, 3, 4]` is a `*[4]u64`, `data buf = mut [0:u8; 1024]` a `*mut [1024]u8`, and `data count = 5:i32` a `*i32` ([3.2](#32-data-declarations-data)). The difference between `data` and a literal written in place is the name: `data msg = "hello"` gives the bytes a name and an address known when the module is built, while an inline `"hello"` has no name and may share its bytes with equal constant literals.

### 1.6 Statements and Line Breaks

Encantis has no statement separator. A block is a sequence of statements and a module a sequence of declarations, each ending where its grammar ends; line breaks are whitespace like any other. `;` is a syntax error between statements (it appears only in a repeat literal, `[v; n]`). Two statements may share a line, `let a = 1 let b = 2`, but one statement per line is how Encantis is written.

An expression goes on as far as the next token can continue it, across line breaks. So a line that starts with a token that can continue an expression continues the expression of the line before: `[` makes an index, `.` a member, and a binary operator (`+`, `-`, `*`, `&&`, `??`, …) an operation, as do `as`, `asbits`, `to`, `within` and `:`. Breaking a long expression before an operator is fine for that reason, and a statement that starts with `[` after one that ends in an expression joins it.

`(` is the exception: a `(` that starts a line starts a statement, and never makes a call of the expression before it. That is what lets an assignment through a pattern, `(a, b) = (b, a)`, follow any statement ([4.5](#assigning-several-variables)). A call's arguments start on the line of what is called, `g(` and then its arguments on the lines after; a line comment between the two, or a block comment that holds a line break, is a line break all the same. Inside parentheses or brackets a `(` on a new line is an operand as anywhere, as after a binary operator.

<!-- spec:begin compile -->

```ents
func g(x: u32) -> u32 => x * 10

test "an expression continues on the next line" {
  let a: u32 = 2
  let b = a
    + 3
  let c = g(
    a)
  let d = a
  (b, c) = (c, b)               // a statement of its own, not a call of a
  let e = a +
    (b)
  assert b == 20
  assert c == 5
  assert d == 2
  assert e == 22
}
```

```ents
func g(x: u32) -> u32 => x
func f() -> u32 {
  let a: u32 = 2
  let c = g
  (a)
  return c
}
```

```errors
'g' is a function, which has no run-time value yet
```

<!-- spec:end -->

The same goes for the statements that take an optional value. `return` takes the expression that follows it, on its line or the next: a bare `return` is written last in its block (where the code after it would never run anyway), or with its `when` on the same line, `return when done`. `break` and `continue` take no value, so `break` followed by an expression is two statements.

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  let x: u32 = 1; let y: u32 = 2
  return x + y
}
```

```errors
Line 2, col 17
```

```ents
global count: u32 = 0

func g() -> u32 => 3

func f(done: bool) {
  if done {
    return
  }
  count += 1
}

func h() {
  return
  g()               // read as return g()
}
```

```errors
cannot assign u32 to ()
```

<!-- spec:end -->

---

## 2. Type System

A type is a number or a bool ([2.2](#22-primitive-types)), a value made of other values — a tuple, a struct or a fixed array ([2.7](#27-tuple-types), [2.8](#28-struct-types), [2.4](#24-fixed-arrays-value-type)) — or a reference to memory: a pointer or a slice ([2.5](#25-pointer-types), [2.6](#26-slices)). A value is held in registers (wasm locals, parameters, results and globals); only what a pointer or a slice points at is in linear memory ([2.3](#23-value-vs-reference-types)). Types are structural: two types written alike are one type, whatever they are named ([2.11](#211-type-names)). Conversions are in [2.10](#210-type-conversions), and the limits on a type's size in [2.12](#212-limits).

### 2.1 Unified Value Model

A compound value is several values held together, and it is held the way its parts are: a tuple, a struct and a fixed array are their parts, one after another, in registers — one wasm value for each part, or several for a part that is itself compound — and a slice is two, its pointer and its length. None of them is in memory unless a pointer points at it.

| Kind | Written | Its parts | Reached by | Wasm values |
|------|---------|-----------|------------|-------------|
| Tuple ([2.7](#27-tuple-types)) | `(u32, f64)` | values, by position | `.0`, `.1`, ... | one per part |
| Struct ([2.8](#28-struct-types)) | `(x: f32, y: f32)` | named fields, which have positions too | `.x`, or `.0` | one per field |
| Fixed array ([2.4](#24-fixed-arrays-value-type)) | `[4]u32` | N elements of one type | `[k]`, `k` a constant | one per element |
| Slice ([2.6](#26-slices)) | `[]u8` | a pointer and a length | `.ptr`, `.len`, `[i]` | two `i32`s |

A function with several results returns them as a tuple. `let` takes a tuple or a struct apart by position (`let (q, r) = f()`) or by name (`let (x:, y:) = p` binds the fields `x` and `y`), and the same pattern without `let` assigns variables that already exist ([4.5](#assigning-several-variables)):

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

func divmod(a: u32, b: u32) -> (u32, u32) => (a / b, a % b)
func swap(p: Point) -> Point => (p.y, p.x)

test "taken apart by position or by name" {
  let (q, r) = divmod(17, 5)
  assert q == 3 && r == 2
  let (x:, y:) = swap(Point(1.0, 2.0))
  assert x == 2.0 && y == 1.0
  (q, r) = divmod(9, 4)
  assert q == 2 && r == 1
  let p = Point(3.0, 4.0)
  assert p.0 == p.x
}
```

The four kinds are related, but no one of them is another:

- A struct's fields have positions as a tuple's do (`p.0` is `p.x`), and a struct value passes for the tuple of its parts without names, `let t: (f32, f32) = p`, but not the other way round: `cannot assign (f32, f32) to Point` ([Structural Coercion](#structural-coercion)). A tuple literal without names gives a struct its fields by position ([2.8](#struct-constructors)), and a function's several results are filled by position from any value ([Returning tuples](#34-functions)).
- A fixed array and a tuple of the same element type are different types: a tuple literal is no array (`cannot assign (int(1), int(2)) to [2]u16`), and an array has no `.0`.
- A slice is made from a tuple of a pointer and a length, `(p, n)` or `(ptr: p, len: n)`, wherever a slice is wanted ([2.6](#26-slices)), but it is not a struct: a pattern does not take it apart (`cannot destructure non-tuple type: []u8`), and it does not convert to or from a struct of the same layout. Read its `.ptr` and `.len`.
- A tuple is one value: given to a function of two parameters it is one argument, not two.
- `==` and `!=` compare numbers, bools and addresses, not compound values: compare a struct, a tuple, an array or a slice part by part.

```ents
type Point = (x: f32, y: f32)
type Span = (ptr: [*]u8, len: u32)

func divmod(a: u32, b: u32) -> (u32, u32) => (a / b, a % b)
func scale(q: u32, r: u32) -> u32 => q * 10 + r

func a(t: (f32, f32)) -> Point => t
func b(s: []u8) -> u32 {
  let (p, n) = s
  return 0
}
func c(s: []u8) -> Span => s
func d() -> u32 => scale(divmod(17, 5))
func e(p: Point, q: Point) -> bool => p == q
```

```errors
cannot assign (f32, f32) to Point
cannot destructure non-tuple type: []u8
cannot assign []u8 to Span
'scale' expected 2 arguments, got 1
argument 1: cannot assign (u32, u32) to u32
'==' cannot be applied to Point and Point
```

<!-- spec:end -->

### 2.2 Primitive Types

| Category | Types | Wasm value | Bytes in memory |
|----------|-------|------------|-----------------|
| Signed integers | `i8`, `i16`, `i32`, `i64` | `i32`, or `i64` for `i64` | 1, 2, 4, 8 |
| Unsigned integers | `u8`, `u16`, `u32`, `u64` | `i32`, or `i64` for `u64` | 1, 2, 4, 8 |
| Wide integers | `u128`, `u256`, `u512` | 2, 4 or 8 `i64`s | 16, 32, 64 |
| Floating point | `f32`, `f64` | `f32`, `f64` | 4, 8 |
| Boolean | `bool` | `i32`, 0 or 1 | 1 |

Integer `+`, `-`, `*`, `<<` and negation wrap when the program runs: the result is reduced to its type's width, in two's complement, and never traps. Division and remainder trap on a zero divisor, and an `i32` or `i64` division of the most negative value by -1 traps too, as wasm's does ([4.1](#41-arithmetic-operators)). A type narrower than 32 bits is held in an `i32`, and its result is reduced to its width: with `b: u8` of 250 and `c: i8` of 127, `b + 10` is 4 and `c + 1` is -128 ([9.3](#93-wasm-type-mapping) says where the compiler masks or sign-extends). A constant never wraps: `250:u8 + 10` is an error ([4.1](#constants-do-not-wrap)). Whether an integer is signed is its type's affair: `i32` and `u32` are the same wasm `i32`, and the operator picks the signed or the unsigned instruction (`/`, `%`, `>>`, the comparisons, widening). The operators themselves are in chapter 4.

<!-- spec:begin compile -->

```ents
func add8(a: u8, b: u8) -> u8 => a + b
func inc8(a: i8) -> i8 => a + 1
func dec(a: u32) -> u32 => a - 1
func bit(b: bool) -> u32 => b as u32

test "integers wrap at their width" {
  assert add8(250, 10) == 4
  assert inc8(127) == -128
  assert dec(0) == 4294967295
  assert bit(3 > 2) == 1
}
```

<!-- spec:end -->

A number written without a concrete type has a [literal type](#33-variables). Messages show it as `int(300)` or `float(2.5)`, as in `cannot assign int(300) to u8`.

**`bool`** is `true` or `false`, and no number. A condition is a `bool`, and an integer is not one; arithmetic and ordering do not take a `bool`. `==`, `!=`, `!`, `&&`, `||` and the bitwise `&`, `|`, `^` do. `b as u32` is 0 or 1; nothing casts to a `bool`, so a number is tested with a comparison, `x != 0` ([2.10](#explicit-casts)).

<!-- spec:begin compile -->

```ents
func ready(n: u32) -> bool {
  if n { return true }
  let b: bool = 1
  return b + 1
}
```

```errors
condition must be bool, not u32
cannot assign int(1) to bool
'+' cannot be applied to bool: cast it to an integer first
```

<!-- spec:end -->

**Wide integers.** The wide integers are unsigned. A `u128` is two `i64`s, a `u256` four, a `u512` eight, least significant first, in registers and in memory alike (in memory, little-endian 64-bit limbs one after another, [9.6](#96-structs-and-slices-in-memory)). These work on them, through helper functions the compiler adds to the module or, for the bitwise operators and `==` and `!=`, one `i64` instruction a limb ([11.5](#115-functions-the-compiler-adds)): `+`, `-` and `*` (wrapping, as on any integer), negation, `~`, `&`, `|`, `^`, the shifts and rotations, all six comparisons, widening from a narrower unsigned integer and between wide types, casts from a signed integer (`x as u128`, sign-extended: `(-1:i64) as u128` has all its bits set), casts to a narrower integer (`x to u64` keeps the low bits), and the builtins `min`, `max` and `abs` ([10.1](#101-numeric-builtins)). **Not implemented** on them, each a compile error: `/` and `%`, casts to and from a float, and the bit counts `clz`, `ctz` and `popcnt`.

<!-- spec:begin compile -->

```ents
func wide(a: u64, b: u64) -> u128 => a:u128 * b
func low(x: u128) -> u64 => x to u64
func high(x: u128) -> u64 => (x >> 64) as u64
func signed(x: i64) -> u128 => x as u128

test "a u128 holds the whole product of two u64s" {
  let p = wide(0xFFFFFFFFFFFFFFFF, 3)
  assert high(p) == 2
  assert low(p) == 0xFFFFFFFFFFFFFFFD
  assert p > 7 && min(p, 7) == 7
  assert high(signed(-1)) == 0xFFFFFFFFFFFFFFFF && low(signed(-1)) == 0xFFFFFFFFFFFFFFFF
  assert (signed(-7) to i64) == -7
}
```

```ents
func half(x: u128) -> u128 => x / 2
func ratio(x: u128) -> f64 => x to f64
func bits(x: u128) -> u8 => popcnt(x)
```

```errors
'/' on u128 is not supported yet
cannot cast u128 to f64: not supported yet
popcnt requires an integer of at most 64 bits, got u128
```

<!-- spec:end -->

#### Ranged Integers

An unsigned integer type can carry an upper bound: `u32#N` holds the values 0 through N - 1. The bound is a compile-time fact and nothing more: a `u32#6` is a plain `u32` in WebAssembly, and no instruction checks it. What it buys is an index that needs no bounds check ([4.7](#47-bounds-checked-indexing)).

The `#` follows an unsigned type name (`u8` to `u512`) directly, with no space on either side. The bound written after it is decimal digits or a name — a `def` or a comptime value parameter ([8.7](#87-comptime-value-parameters)) — and any other constant is written in parentheses: `u32#(0x10)`, `u32#(n - 1)`. It is computed as a length is ([2.4](#24-fixed-arrays-value-type)). A bound is at least 1 (`range bound must be at least 1: u32#0 has no values`) and at most the number of values the type has: `u8#256` is the same type as `u8`, and `u8#300` is `range bound 300 is too large for u8, which has 256 values`. Signed and float types take no bound, and `i32#4`, `u32 #6`, `u32#0x10` and `u32#n-1` are syntax errors: write `u32#(n - 1)`.

A value has a range when the compiler can see one:

- a constant that fits it: `let i: u32#6 = 5`;
- a loop's counter or index: `for i in 6` is a `u32#6`, as `for i in n` is with `n` a constant (a `def`, a value parameter, `p.len`), `for i in n` with a ranged `n: u32#4` a `u32#3`, and the index of `for i, x in p` over a `*[N]T` a `u32#N` ([5.2](#52-loops));
- an operator with a constant `K` whose value is known: a literal, a `def`, typed or not, a value parameter, the `.len` of a fixed array however it is reached (`p.*.len`), `sizeof(T)`, a typed literal (`7:u32`), or arithmetic on these (`x & (n - 1)`, `x % (2 * 4)`, `x >> (32 - 3)`), but not an `if` of constants. With a typed `def m = 7:u32`, `x & m` is a `u32#8`, and `x % sizeof(u64)` a `u32#8`. A constant with no type is its exact value ([Comptime Literal Promotion](#comptime-literal-promotion)): `x & ((0 - 1) + 16)` is a `u32#16`; a typed one is computed in its type, so `x & ~15:u32` is a `u32#4294967281`. A constant count is below the value's width ([4.2](#42-bitwise-operators)). A ranged operand widened to the other operand's type keeps its range: with `i: u8#4`, `i * p.len` for a `*[2]T` is a `u32#7`:
  - `x + K`, with `x` ranged (`#N`), is `#(N + K)`, and `x * K` (K above 0) is `#((N - 1) * K + 1)`: a `u32#4 * 2` is a `u32#7`. The constant may stand on either side;
  - `K - x`, with `x` ranged (`#N`) and `K` at least `N - 1`, is `#(K + 1)`: with `i: u32#32`, `31 - i` is a `u32#32`, so a reverse walk `s[31 - i]` needs no check. Where `K` is below `N - 1` the difference can wrap, and it is a plain `u32`;
  - for any unsigned `x`, ranged or not, `x & K` (either side) is `#(K + 1)`, `x % K` (K above 0, on the right) is `#K`, `x / K` (K above 0, on the right) is at most the most `x` is over K, and `x >> K` keeps the bits that are left, in every unsigned type: a `u32 >> 29` is a `u32#8`, a `u32#256 >> 5` and a `u32#256 / 32` a `u32#8`, a `u8 >> 2` a `u8#64`. A constant with a type is such an `x` too. When both operands give bounds, the tighter one holds. Both `12:u32 & 7` and `7:u32 & max(255:u32, 5)` are `u32#8`. A literal count must be below the width of `x`'s type ([4.2](#42-bitwise-operators)): `x >> 32` on a `u32` is an error. When `x` has a smaller range of its own, it keeps that one;
  - a `u8` or a `u16` is bounded by its width, so a `u8` indexes a `*[256]T` with no check. Its arithmetic wraps, and the `x + K` and `x * K` rules above are for an `x` with a range of its own, so with `b: u8`, `b + 1` and `b * 3` are plain `u8`s, bounded by the width, and index a `*[256]T` with no check too. A ranged `u8` or `u16` whose N + K (or (N - 1) * K + 1) passes the width wraps too, and is then a plain `u8` or `u16`: with `b: u8#200`, `b + 100` and `b * 2` are `u8`s, and index a `*[256]T` with no check. A `u32` whose bound would pass 2^32 is a plain `u32` the same way;
- a sum or a product of two ranged values, where it can't wrap: with `x` a `#N` and `y` a `#M`, `x + y` is `#(N + M - 1)` and `x * y` is `#((N - 1) * (M - 1) + 1)`, the most each can be added or multiplied, and one more. With `row: u32#5` and `k: u32#6`, `row * 8 + k` is at most 4 * 8 + 5, a `u32#38`. Where that most is past the largest value of the type they are computed in, it may wrap, and is plain: a `u8#200 + u8#100` is a `u8`. A value with no range of its own gives none: with `n: u32`, `row + n` is a `u32`;
- a remainder by a ranged value, which it is below: with `n: u32#85`, `i % n` is a `u32#84` for any `i: u32`, as a divisor of 0 traps. Of a ranged or a constant `x`, `x % n` and `x / n` are at most `x`, whatever `n` is: `9 / n` is a `u32#10`;
- `x - y` with `x` ranged (`#N`), where a comparison says that `y` is at most `x` (**Two values**, below), so that it can't wrap: it is at most `x`, and `x - K` is `#(N - K)`. With `n: u32#49`, `n - 1` is a `u32#48` after `if n > 0`, or after `return when i >= n`, and fits a place that takes only that. `n -= 1` is the same of a ranged variable or field. As for all that is known of two values, both are of 32 bits or fewer: a `u64` less a value is a plain `u64`;
- `min` of an unsigned type when any operand is ranged or a constant: it is at most each operand, so it has the smallest of their ranges, a constant `K`'s being `#(K + 1)` whatever range its type has (`min(n, 2:u32#8)` is a `u32#3`). With `n: u32`, `min(n, 8)` is a `u32#9`, and with `i: u32#4`, `min(i, 2)` is a `u32#3` and `min(i, 7)` a `u32#4`;
- **values that join**: the elements of an array literal, the branches of an `if`, a value and the fallback of its `??`, and the operands of `max`. Values that agree on a type ([3.3](#33-variables)) keep the larger of their bounds in it. A ranged value's bound is its own, a plain unsigned value's is the number of values of its type (256 for a `u8`), and a constant's is its value plus one; a bound that is all of the agreed type is the plain type. With `x: u32`, `b: u8`, `w: u64#9` and `j: u32`, `[x & 15, 255]` is two `u32#256`s, which fit a `[2]u8`, and so are `if c { x & 15 } else { b }` and `max(x & 15, 255)` a `u32#256`; `[w, j]` is two `u64#4294967296`s, which fit a `[2]u32`; and `[x & 15, x]` is two `u32`s. Each field of tuples that join, and each element of arrays that do, has its own. A named struct whose parts have ranges joins as the struct it names: with `rs: []R` and `type R = (a: u32#16, n: u8)`, `rs[y] ?? (a: x, n: 1)` is an `(a: u32, n: u8)`, and `rs[y] ?? (a: x & 7, n: 1)` is an `R`, as the fallback is one. Signed types have no range, so `if c { x & 15 } else { -1 }` is an error, as before;
- a comparison that narrows it, and a `let` of a ranged value, up to the variable's first assignment (below);
- a cast, `x as u32#N`, which is not checked (below);
- a typed unsigned constant, whose range is its value: `5:u32` is a `u32#6`, and so is a typed `def` of 5, `sizeof(T)` of 5, the `.len` of a `*[5]T` and a value parameter given 5 ([8.7](#87-comptime-value-parameters)). Where it is assigned, it fits any integer type that holds a `u32#6`, as any value of that range would: a narrower unsigned type, a range, a signed type (`let y: u8 = 5:u32`, `(head: 5:u32)` for a `u32#2147483649` field, `let s: i8 = 5:u32`), in a `let`, an argument, a field, a result, a global, an array literal and a `data`'s elements alike. One too large says its value, `cannot assign u32 to u8: 300 does not fit`. A signed constant has no range, and keeps its type's rules: `1:i8` is no `u8`, as no `i8` is. Beside an operator it is a typed value as any other: with `b: u8`, `b + 5:u32` is a `u32`.

A place that takes its type from its value takes the plain type, for a range is a fact about a value and other values will be written to the place: a variable, a `global`, a `data`, a literal laid out (`&[…]`) and an inferred type argument ([8.2](#82-calling-a-generic-function)) alike. `global v = [5:u32, 6]` is a `[2]u32`, `data t = [0:u32#4, 7]` a `*[2]u32` and `let p = &[x & 15, 3]` a `*[2]u32`. To keep the range, write the place's type: `let p: *[2]u32#16 = &[x & 15, 3]`. A type with a name was written, and the parts of a struct, a tuple or a fixed array that has one keep the ranges they were declared with: `&R(x & 15, 1)` is a `*R`, and with `type S = [2]u32#4`, `let r = d` of a `d: S` is an `S`. (A number has no parts: with `type I = u32#4`, `let r = d` of a `d: I` is a `u32`.) An index in the value is no part of it: with `t: *[16]u32` and `k: u32#5`, `&[t[max(k, 9)], 1]` needs no check. A `let` is a variable of the plain type with the range up to its first assignment (**Assigning**, below): after `let a = [x & 3, b]`, `a[0]` is a `u32#4`, its own range, and `a[1]` a `u32#256`, the one the elements agreed on. What lies in memory has no such range, since a write through a pointer could change it.

Nothing else gives a range: `x - y` where nothing says that `y` is at most `x`, `x | K`, `x << K`, and any other operator on two variables are plain `u32`s. So a proven index is written with the operators that keep one: `x * 8`, not `x << 3`. A range bounds a value from above only, and no comparison says anything of `K1 + x`, so `(K1 + x) - K2` drops the range `K1 + x` has; the constant part written first, `(K1 - K2) + x`, keeps it, and the error says so where that would fit: with `x = u % 36`, `0x41 + x - 10` given for a `u8` is `cannot assign u32 to u8: a range bounds a value from above only, so '-' drops it; write the constant part first, 0x37 + x`.

<!-- spec:begin compile -->

```ents
data table = [0:u8; 16]

func written(x: u32) -> u8 {
  let p: *[2]u32#16 = &[x & 15, 3]
  return table[p[0]]
}
func plain(x: u32) -> u8 {
  let p = &[x & 15, 3]
  return table[p[0]] ?? 0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
data table = [0:u8; 16]

func f(x: u32) -> u8 {
  let p = &[x & 15, 3]
  return table[p[0]]
}
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): 'p' has the plain type of its value; to keep the range, write its type, p: *[2]u32#16
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
def size = 8

data squares = [0:u32, 1, 4, 9, 16, 25, 36, 49]

func square(i: u32#size) -> u32 => squares[i]
func masked(x: u32) -> u32 => squares[x & 7]
func top(x: u32) -> u32 => squares[x >> 29]
func odd(i: u32#4) -> u32 => squares[i * 2 + 1]
func bucket(h: u32#256) -> u32 => squares[h >> 5]
func shelf(h: u32#256) -> u32 => squares[h / 32]
func next(i: u32, n: u32#9) -> u32 => squares[(i + 1) % n]   // below n
func before(i: u32#9) -> u32 => if i > 0 { squares[i - 1] } else { 0 }
func evens() -> (total: u32) {
  total = 0
  for i in 4 { total += squares[i * 2] }
}
func last(i: u32#(size - 1)) -> u32 => squares[i + 1]
func nibble(x: u32#(0x10)) -> u32 => squares[x >> 1]
func reverse(i: u32#size) -> u32 => squares[7 - i]
func after(i: u32#size) -> u32 => squares[i + 1] ?? 0    // i + 1 may pass the end
def mask = 7:u32
func cell(row: u32#2, k: u32#4) -> u32 => squares[row * 4 + k]   // at most 1 * 4 + 3
func typed(x: u32) -> u32 => squares[x & mask] + squares[x % sizeof(u64)] + squares[x >> 29:u32]

test "a ranged index needs no check" {
  assert square(3) == 9
  assert masked(13) == 25
  assert top(0xFFFFFFFF) == 49
  assert odd(3) == 49
  assert bucket(255) == 49
  assert evens() == 56
  assert last(6) == 49
  assert nibble(15) == 49
  assert after(6) == 49 && after(7) == 0
  assert reverse(0) == 49 && reverse(7) == 0
  assert typed(9) == 1 + 1 + 0
  assert cell(1, 3) == 49
}
```

A typed unsigned constant fits what holds its value:

```ents
def five = 5:u32
type Ring = (head: u32#2147483649, count: u32)

func small() -> u8 {
  let a: u8 = 5:u32
  let b: u8 = five
  let c: u8 = sizeof(u64)
  return a + b + c
}
func ring() -> Ring => (head: 5:u32, count: 0)
func slot() -> u32#8 => five
data bytes: *[2]u8#4 = [3:u32, five - 3:u32]

test "a typed unsigned constant's range is its value" {
  assert small() == 18
  assert ring().head == 5 && slot() == 5
  assert bytes[0] == 3 && bytes[1] == 2
}
```

```ents
func big() -> u8 => 300:u32
func signed() -> u8 => 1:i8
func wide() -> u32#8 => 8:u32
```

```errors
cannot assign u32 to u8: 300 does not fit
cannot assign i8 to u8
cannot assign u32 to u32#8: 8 does not fit
```

An index whose range may pass the length proves nothing, and is checked like any run-time index ([4.7](#47-bounds-checked-indexing)): `if let` or `??` resolves it, as in `after` above, and read bare it is an error, `index type u32#9 may exceed *[8]u32 bounds` while it has a range and `runtime index on *[8]u32 requires 'if let' or '??'` once the range is gone:

```ents
data squares = [0:u32, 1, 4, 9, 16, 25, 36, 49]

func a(i: u32#4) -> u32 => squares[i << 1]
func b(i: u32#8) -> u32 => squares[i - 1]
func c(i: u32#8) -> u32 => squares[i + 1]
func d(i: u32#4, j: u32#4) -> u32 => squares[i - j]      // may wrap
func sum(i: u32#4, j: u32#6) -> u32 => squares[i + j]    // at most 3 + 5
func part(i: u32#4, n: u32) -> u32 => squares[i + n]     // n has no range
func e(i: u32#9) -> u32 => squares[7 - i]                // 7 - 8 wraps
func letter(u: u32) -> u8 {
  let x = u % 36
  return 0x41 + x - 10
}
```

```errors
runtime index on *[8]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[8]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#9 may exceed *[8]u32 bounds
runtime index on *[8]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#9 may exceed *[8]u32 bounds
runtime index on *[8]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[8]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u8: a range bounds a value from above only, so '-' drops it; write the constant part first, 0x37 + x
```

<!-- spec:end -->

A sum or a product on a ranged `u8` that may pass 256 wraps, and is a plain `u8`, which a `*[256]T` takes:

<!-- spec:begin compile -->

```ents
data table = [0:u8; 256]

func shifted(b: u8#200) -> u8 => table[b + 100]   // a u8: wrapped into 0..255
func doubled(b: u8#200) -> u8 => table[b * 2]

test "a u8 that wraps indexes a *[256]u8" {
  assert shifted(199) == 0
  assert doubled(150) == 0
}
```

<!-- spec:end -->

Joins, run and refused:

<!-- spec:begin compile -->

```ents
data squares = [0:u32, 1, 4, 9, 16, 25, 36, 49]
data steps: []u32#4 = [3, 1]

func pair(x: u32, b: u8) -> [2]u8 => [x & 15, b]            // a u32#16 and a u8: u32#256
func top(x: u32) -> [2]u8 => [x & 15, 255]                  // so are these
func both(w: u64#9, j: u32) -> [2]u32 => [w, j]             // u64#4294967296
func digit(x: u32, c: bool) -> u8 => if c { x & 15 } else { 255 }
func least(x: u32) -> u8 => max(x & 15, 10)                 // a u32#16
func step(i: u32) -> u8 => steps[i] ?? 9                    // a u32#10
func table(x: u32, c: bool) -> u32 => squares[if c { x & 3 } else { 7 }]
func fields(c: bool, x: u32) -> (u8, u32) => if c { (x & 15, x) } else { (200, 1) }

test "values that join keep the larger of their bounds" {
  assert pair(0x1F, 200)[0] == 15 && pair(0, 200)[1] == 200
  assert top(0x25)[0] == 5 && top(0)[1] == 255
  assert both(8, 4294967295)[0] == 8 && both(8, 4294967295)[1] == 4294967295
  assert digit(0x1F, true) == 15 && digit(0, false) == 255
  assert least(3) == 10 && least(12) == 12
  assert step(0) == 3 && step(5) == 9
  assert table(6, true) == 4 && table(0, false) == 49
  assert fields(true, 0x1F).0 == 15 && fields(false, 0).0 == 200
}

test "a variable of a join is plain once it is assigned" {
  let x: u32 = 1000
  let k = if x > 5 { x & 15 } else { 255 }
  let byte: u8 = k
  assert byte == 8
  k = x
  assert k == 1000
}
```

```ents
func digit(x: u32, c: bool) -> u8 => if c { x & 15 } else { 256 }
func wide(w: u64#9, p: u64) -> [2]u32 => [w, p]
func neither(x: u32) -> [2]u8 => [x & 15, x]
func table(p: *[8]u32, x: u32) -> u32 => p[max(x & 3, 8)]
```

```errors
cannot assign u32#257 to u8
cannot assign u64 to u32
cannot assign u32 to u8
index type u32#9 may exceed *[8]u32 bounds (max index 8 >= 8)
```

<!-- spec:end -->

**Assigning.** A ranged type takes a value whose bound fits in it. A ranged value's bound is its own; a plain unsigned value's is the number of values of its type, 256 for a `u8`. So `u8#8` fits `u8#16`, which fits `u8`; a `u8` fits a `u32#256` and a `u32#300`; and a plain `u32` fits no `u32#N` below `u32#4294967296` (`cannot assign u32 to u32#6`), nor does a constant too large (`cannot assign int(6) to u32#6`). A `u8` fits a `u8#256`, which holds every `u8`, and a `u8` or a `u8#200` fits no `u32#4` (`cannot assign u8 to u32#4`). A ranged type widens to its plain type and on, like it (`u32#4` to `u32` to `i64`), and converts to any integer type that holds its whole range, a narrower or a signed one too: a `u32#256` is a `u8`, a `u32#16` a `u8#16`, a `u32#128` an `i8` ([Implicit Widening](#implicit-widening)). A `let` with no type of a ranged value is a variable of the plain type: `let k = x & 15` is a `u32`, so `k = x` and `k += 1` assign it. Its range is a narrowing, as a comparison's is (**Narrowing**, below): from the `let` up to the variable's first assignment `k` is a `u32#16`, and indexes a `*[16]T` with no check; after `k = x`, or `k &= 7`, it is a plain `u32`, so index with `k & 7` or bind it, `let j = k & 7`. A `let` with a plain type written, `let k: u32 = x & 15`, narrows the same way. A struct, tuple or fixed array held in registers is its parts, so each part is such a variable (**Parts**, below): after `let t = (x & 7, n)`, `t.0` is a `u32#8` until it is assigned, and takes any `u32`. A variable declared with a ranged type (`let k: u32#16 = x & 15`, a parameter `k: u32#16`) keeps that range for good: `k = x` is refused, and a compound assignment has to leave the result in it (`k &= 7`, `k >>= 1` and `k %= 4` do; `k += 1` does not, [Compound Assignment](#compound-assignment)).

<!-- spec:begin compile -->

```ents
func f(x: u32) -> u32 {
  let i: u32#6 = 6
  let j: u32#6 = x
  let k: u32#16 = x & 15
  k += 1
  k = x
  return 0
}
```

```errors
cannot assign int(6) to u32#6
cannot assign u32 to u32#6
cannot assign u32#17 to u32#16 (the result of '+=')
cannot assign u32 to u32#16
```

```ents
func whole(x: u8) -> u8#256 => x          // OK: every u8
func wide(x: u8) -> u32#256 => x          // OK
func four(x: u8#4) -> u32#4 => x          // OK
func byte(x: u32#256) -> u8 => x          // OK: a narrower type that holds the range
func nibble(x: u32#16) -> u8#16 => x      // OK
func narrow(x: u8) -> u32#4 => x
func past(x: u8#200) -> u32#100 => x
func over(x: u32#257) -> u8 => x
```

```errors
cannot assign u8 to u32#4
cannot assign u8#200 to u32#100
cannot assign u32#257 to u8
```

<!-- spec:end -->

**Narrowing.** A `let` of a ranged value narrows the variable it declares to that range (**Assigning**, above), and comparing an unsigned variable (a parameter, a `let`, a loop's variable, an `if let` binding, or a part of one held in registers, **Parts** below) with a constant — a literal, a `def` (typed or not), a value parameter, `sizeof(T)`, the `.len` of a `*[N]T`, or arithmetic on these — narrows its range wherever the comparison is known to hold. Any of the six comparisons narrows, with the constant on either side: where they hold, `x < 12`, `x <= 11`, `12 > x` and `11 >= x` each make `x` a `u32#12`, and `x == 3` makes it a `u32#4`; `x >= 12`, `x > 11` and `x != 3` narrow where they are false.

Compared with any other value, a variable is bounded by the most that value can be, which its type says: with `n: u32#11`, at most 10, `x < n` makes `x` a `u32#10`, and `x <= n` and `x == n` a `u32#11`. `n` may be anything with a range: a global, a field in memory, a parameter, a call's result, a variable narrowed before. Its type is also enough where it is narrower than `x`'s (with `n: u8`, `x < n` makes a `x: u32` a `u32#255`); with a plain `n: u32` there is nothing to know. What `x` gets is a number, found from `n`'s type when they are compared, and it is a fact about `x` alone: it holds however `n` is assigned afterwards. Where both sides are variables each is bounded by the other: after `assert x >= y` with `x: u32#10`, `y` is a `u32#10`. Where `n` can only be 0 (a `u32#1`), `x < n` never holds, and `x` is a `u32#1` in the code that never runs.

**Where a comparison holds.** What a comparison says holds wherever it must have been true, up to the first write that can have run since of anything it is about. That is one rule, for the range of a variable and for what is known of two values (**Two values**, below). A condition must have been true, or false, in these places and in the blocks nested in them:

- on the right of `&&`, where the left side holds, and on the right of `||`, where the left side is false, since the right side runs only there: `x < 12 && buf[x] == 0` needs no check. So a chain bounds each variable by the one before it: `n <= 10 && x < n` makes `n` a `u32#11` and then `x` a `u32#10`, and so does `return when n > 10 || x >= n` for the rest of the block. Written the other way round, `x < n && n <= 10`, `x` is compared with an `n` that may be anything, and only `n` is narrowed;
- inside an `if` or `elif` branch (it holds), and in the later `elif` and `else` branches (the earlier conditions are false), also in an `if` with `if let` or `elif let` branches, whose values are no conditions and narrow nothing;
- in the value of `return v when c`, which is computed only where `c` holds: `return buf[x] when x < 12` needs no check;
- in the body of `while c { ... }`, as each pass starts where `c` has just held; and in the rest of the block after the loop, where `c` is false, unless a `break` leaves the loop;
- in the body of a `for`, which compares as it counts: in `for k in n`, `k < n`, and in `for i, x in s` over a slice, `i < s.len`, with the `n` and the `s` there were where the loop started;
- in the rest of a block after `return ... when c`, `break when c` or `continue when c` (`c` is false), and after `assert c` (`c` holds): an `assert` is `if !c { unreachable }`, so `assert i < 6` makes `i` a `u32#6` for what follows, with the same wasm;
- in the rest of a block after an `if`, where it holds in every branch of the `if` that can reach its end. A branch that always exits (its last statement is a `return`, `break` or `continue` with no `when`, or a trap: `unreachable` or `assert false`) reaches no end. One that does knows its own condition and the earlier ones' being false, and an `if` with no `else` also ends where all its conditions are false. So `c` is false after `if c { return 0 }`, `x` is a `u32#12` after `if x < 12 { ... } else { return 0 }`, and after `if x < 4 { ... } elif x < 8 { ... } else { return 0 }` it is a `u32#8`, the wider of the two that end. A branch of an `if let` or `elif let` that can reach the end narrows nothing after the `if`;

`!` turns a whole condition around, a comparison or an `&&` or `||` of comparisons: inside `if !(x >= 12 || y >= 12)` both are below 12, and so they are after `if !(x < 12 && y < 12) { return 0 }`. `&&` combines bounds, each side narrowing its own variable whatever the other side is (`x < 8 && y < n` narrows `x` though a plain `n: u32` bounds nothing). `||` narrows only where it is false: inside `if x < 4 || y < 4` neither is narrowed. The comparison written is the bounds check, so nothing else runs.

<!-- spec:begin compile -->

```ents
data buf = mut [0:u8; 12]

func put(x: u32, v: u8) {
  if x < buf.len {
    buf[x] = v                   // x is a u32#12 in this branch
  }
}
func get(x: u32) -> u8 {
  return 0 when x >= buf.len
  return buf[x]                  // and here: the return above guards it
}
func sum(x: u32, y: u32) -> u8 {
  if x >= buf.len || y >= buf.len { return 0 }
  return buf[x] + buf[y]         // both are below 12 where the || is false
}
func total(xs: []u32) -> (tally: u32) {
  tally = 0
  for x in xs {
    continue when x >= buf.len
    tally += buf[x]              // a loop's variable narrows too
  }
}
func first(x: u32) -> u8 {
  if x < buf.len { buf[x] += 1 } else { return 0 }
  return buf[x]                  // the else exits: x < 12 is all that reaches here
}
func third(x: u32) -> u8 => if x == 3 { buf[x] } elif x == 5 { buf[x] + 1 } else { 0 }
func flipped(x: u32) -> u8 {
  if 3 == x { return buf[x] }    // the constant on the left narrows too
  return 0
}
func bump(x: u32) -> u8 {
  let i = x % buf.len            // a u32, and a u32#12 up to its first assignment
  buf[i] += 1
  i += 1                         // assigned: a plain u32 from here on
  return buf[i % buf.len]
}
func checked(x: u32) -> u8 {
  assert x < 12                  // traps where it is false, so x is a u32#12 after it
  return buf[x]
}
func dir(k: u32) -> u32#6 {
  if k >= 6 { assert false }     // a branch that traps reaches no end
  return k
}

test "a comparison with a constant narrows" {
  put(3, 7)
  put(40, 9)
  assert get(3) == 7
  assert get(40) == 0
  assert sum(3, 3) == 14
  assert total(&[3, 40, 3]) == 14
  assert first(3) == 8 && first(40) == 0
  assert third(3) == 8 && third(5) == 1 && third(4) == 0
  assert flipped(3) == 8
  assert bump(14) == buf[3] && buf[2] == 1
  assert checked(3) == buf[3] && dir(5) == 5
}
```

A variable compared with a value that has a range, and a chain of two comparisons:

```ents
export memory
data scores = mut [0:u32; 10]
type Row = (n: u32#11)
data row = mut Row(0)
global players: u32#11 = 2

func add(i: u32, points: u32) {
  assert i < players             // players is at most 10, so i is a u32#10
  players = 0                    // what i is known to be doesn't change
  scores[i] += points
}
func last(i: u32) -> bool => i < row.n && scores[i] == 7    // the right side runs where i < row.n
func best(count: u32, i: u32) -> u32 {
  return 0 when count > 10 || i >= count    // past it, count is a u32#11 and i a u32#10
  return scores[i]
}
func up_to(i: u32#10, j: u32) -> u32 {
  assert i >= j                  // j is at most i
  return scores[j]
}

test "a comparison with a ranged value narrows" {
  add(1, 7)
  row.n = 2
  assert last(1) && !last(2)
  assert best(2, 1) == 7 && best(1, 1) == 0 && best(99, 1) == 0
  assert up_to(3, 1) == 7
}
```

An `if let` or `elif let` branch among them changes none of this: the conditions narrow in the branches as they would without it.

```ents
data buf = mut [0:u8; 12]

// The byte p points at, else buf's at x.
func at(p: ?*u8, x: u32) -> u8 {
  if let b = p {
    return b.*
  } elif x < buf.len {
    return buf[x]                // the elif's condition holds here
  }
  return 0
}
// buf's at x where x < 12 and p is none, else 0.
func near(x: u32, p: ?*u8) -> u8 => if x >= buf.len { 0 } elif let b = p { 0 } else { buf[x] }

test "an if let among the branches narrows nothing" {
  buf[2] = 5
  assert at(none, 2) == 5
  assert at(none, 40) == 0
  assert near(2, none) == 5
  assert near(2, &buf[0]) == 0
}
```

Compare with the array's own `.len`, or with the `def` that sizes it, rather than writing its length again.

**Parts.** A struct, tuple or fixed array in a variable is its parts, each in registers of its own ([9.2](#92-by-value-vs-by-reference-passing)), so a part is narrowed as a variable is, by a comparison or by the `let` that gives it a ranged value: `t.0`, `c.at`, `v[1]`, `t.0.1`, also the `len` of a slice. A part written by name and by position is one part. The narrowing lasts up to the first assignment of that part or of what holds it (`t.0 = v`, `t = (a, b)`); assigning another part leaves it, also in a nested function. The type of the variable, with no type written, is the plain one: `let t = (x & 7, n)` is a `(u32, u32)`, as `let k = x & 7` is a `u32`. A type that is written keeps its ranges for good, `let t: (u32#8, u32) = …`, which the error at a use says to write where every value given to `t` fits it, and so does a named one, the struct `R(x & 7, n)` with a field `n: u32#8`. Read whole, `t` has the ranges its parts have then, and a `[N]T` the widest of its elements'. A value whose parts are ranged is given where the plain parts are wanted, since in a register a range is nothing (`let t = (x & 7, 1:u32)` is an argument for a `(u32, u32)`).

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32, size: u32)

func read(x: u32, n: u32) -> u8 {
  let t = (x & 7, n)
  let v = buf[t.0]               // t.0 is a u32#8
  t.1 = 50                       // another part
  v += buf[t.0]
  t.0 = n                        // a plain u32 from here
  return v + (buf[t.0] ?? 1)
}
func take(c: Cursor) -> u8 {
  return 0 when c.at >= buf.len
  return buf[c.at]               // a parameter's field, in registers
}
func sum(p: (u32, u32)) -> u32 => p.0 + p.1

test "each part of a variable is narrowed on its own" {
  buf[2] = 5
  assert read(10, 40) == 11
  assert take(Cursor(2, 0)) == 5
  assert take(Cursor(40, 0)) == 0
  let t = (buf[2] & 7, 1:u32#2)
  assert sum((t.0, t.1)) == 6
}
```

```ents
data buf = mut [0:u8; 12]
type R = (n: u32#8, m: u32)

func whole(x: u32, n: u32) -> u8 {
  let t = (x & 7, n)
  t = (n, n)
  return buf[t.0]
}
func named(x: u32, n: u32) {
  let t: (u32#8, u32) = (x & 7, n)
  t.0 = n
  let r = R(x & 7, n)
  r.n = n
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#8
cannot assign u32 to u32#8
```

**Two values.** A comparison of two unsigned numbers is also a fact about the pair: after `assert from <= end && end <= row.len`, `from` is at most `end`, so `row[from..end]` is proven, and after `assert i < s.len`, `i` is below the length of `s`, so `s[i]` is. `<`, `<=` and `==` say it, with `>` and `>=` the other way round, and so do their opposites where they are false. `x != 0` says what `x > 0` does, that `x` is at least 1; `!=` says nothing of any other number, or of two values. What is above another value is above 0 too, whatever the other is: after `return when i >= s.len`, and in the body of a `for` over `s`, `s.len` is at least 1. Each side is a constant or a sum: a variable or a part of one, the `len` of a slice, a field or an element in memory, or what `+`, `-` and a product with a constant make of them ([Filling and Copying](#filling-and-copying)). The `len` of a type view is its own: `b < s.u32.len` proves `s.u32[b]`, and `b < s.len` doesn't, as `s.u32` has fewer elements. Where the length of the source is a number, so is the view's: that many bytes over the width of the view's element, rounded down. `let v = row[..8]` has 8 elements, so `v.u32` has 2 and `v.u32[1]` is proven. A variable that a `let` gives a sum is that sum, so after `let n = s.len`, `at <= n` and `at <= s.len` are one fact.

A fact is used as it was compared, and never rearranged, as a sum may wrap: `at + 4 <= s.len` says nothing of `at`, which may be the largest number, so a range `s[at..at + 4]` needs to know that `at + 4` did not wrap as well: `at <= at + 4`, or a number that `at` is at most (below). Nor are two facts put together, but through a number: from `a <= b` and `b <= c` nothing is known of `a` and `c`, and from `a <= 8` and `8 <= c`, `a <= c` is. So after `a.len == b.len`, an `i` below `a.len` proves `a[i]` and not `b[i]`. Take the slice that has the length instead: `b[..a.len]` is proven by the comparison, its length is `a.len`, and `i` is in it. The compiler keeps no length that nothing reads, so in a release build it compiles to what `b.ptr[i]` does:

```ents
func same(a: []u8, b: []u8) -> bool {
  return false when a.len != b.len
  let other = b[..a.len]
  for i, c in a {
    return false when c != other[i]
  }
  return true
}
```

**A sum that cannot wrap.** One thing is worked out, of a sum and its own constant: the constant moves the sum the way it says, where the sum cannot wrap. A sum is its values and one constant, however it is written: `n - 1 - 1` and `n + 1 - 3` are `n` less 2, and `n - m - 1` is `n - m` less 1. With `x` the values and `K` a constant of 1 or more:

- `x - K` is below `x` where `x` is known to be at least `K`. A comparison of `x` with a constant says so (`x > 0`, `x >= 1` and `x != 0` say it of 1), and `i < x` says it of 1. Nothing else does. `x - K` is then below all that `x` is known to be at most. After `assert v.len > 0`, `v.len - 1` is below `v.len`, so `v[v.len - 1]`, the last element, is proven. After `assert n > 0 && n <= v.len`, `v[n - 1]` is, and `v[n - 2]` is not.
- `x + K` is above `x` where `x` is known to be at most 4294967295 - `K`. `x + K` is then above all that is known to be at most `x`. After `assert at <= 1000 && at + 4 <= s.len`, `at` is below `at + 4`, so `s[at..at + 4]` is proven.

What `x` is at most is known as it is of any value: `x` is the same sum, or a comparison said so, or the most `x` can be is at most the least the other can. The most `x` can be is a constant it was compared with, or, where `x` is one value, what the range of its type says: a `len: u32#(n + 1)` is at most `n`, so `buf[len - 1]` is proven on a `*[n]T` after `assert len > 0`, and with `at: u32#13`, `row[at..at + 4]` is proven on a `*[16]u8`. Each fact used must hold where the sum is read. A place that a call in the expression may write is read as two values, before the call and after it, and nothing is known between them: with an `f` that writes `n`, `n - f()[..n].len` may wrap.

Nothing else is worked out. The sum that is moved is the index or the bound itself, set against its own values: after `assert i <= 1000 && i + 1 < s.len`, `s[i]` is not proven, as `i + 1`, which was compared, is another sum than `i`. What is taken away must be a constant: `a <= b && b <= s.len` says nothing of `b - a`. And a sum of narrower numbers, which wraps at their width, is no sum here: with `n: u8`, write `n as u32 - 1`.

A fact holds where a narrowing does and lasts as long, up to the first write of anything it reads: what lies in memory is written by any write to memory, any call, and any literal after `&` that has a computed part, which is stored into its one cell each time it runs (`&[x, 3]`; `&[1, 3]`, of numbers written out, is laid out when the program is compiled and writes nothing; a variable, an operator or a call in the literal counts as computed, whatever its value, and a `def` there counts as what it is written as). A global may be written under another name, and makes no fact: copy it to a local first. The copy is a value of its own: after `let n = t.n` and `let cells = t.cells[0..n]`, `cells` has `n` elements, whatever is then written to memory, so `for i in n` proves `cells[i]` in a loop that stores. Facts are used for four things: whether an index is below the length of what it is into ([4.7](#47-bounds-checked-indexing)), which takes a `<`, as `i <= s.len` is not enough; the bounds of a range ([4.8](#48-slicerange-syntax)); whether the bytes of a fill or copy fit in 32 bits; and whether a difference of a ranged value keeps a range ([Ranged Integers](#ranged-integers)). A fact gives no variable a type: only a range does, and a ranged parameter or field takes only that.

```ents
data row = mut [0:u8; 16]

func sum(from: u32, end: u32) -> (total: u32) {
  assert from <= end && end <= row.len
  total = 0
  for c in row[from..end] { total += c }    // a []mut u8, with no check of its own
}

func four(s: []u8, at: u32) -> []u8 {
  let n = s.len
  assert at <= at + 4 && at + 4 <= n        // at + 4 may wrap, so both are asked
  return s[at..at + 4]
}
func start(s: []u8) -> []u8 {
  return s when s.len < 4
  return s[..4]
}
func words(s: []u8) -> (total: u32) {
  total = 0
  for k in s.u32.len { total += s.u32[k] }  // k < s.u32.len
}
func second() -> u32 {
  let v = row[..8]
  return v.u32[1]                           // v.u32 has 8 / 4 elements
}
func last(v: []u8) -> u8 {
  return 0 when v.len == 0
  return v[v.len - 1]                       // v.len is 1 or more: one less is below it
}
func before(v: []u8, n: u32) -> u8 {
  assert n > 0 && n <= v.len
  return v[n - 1]                           // below n, which is at most v.len
}
func all_but_last(v: []u8) -> []u8 {
  return v when v.len == 0
  return v[..v.len - 1]
}
func four_at(s: []u8, at: u32) -> []u8 {
  assert at <= 1000 && at + 4 <= s.len      // at most 1000, so at + 4 does not wrap
  return s[at..at + 4]
}
func four_of(at: u32#13) -> []mut u8 => row[at..at + 4]
type Table = (n: u32, cells: [*]mut u8)
data table = mut Table(5, row)

func clear(t: *mut Table) {
  let n = t.n                               // the size is a field beside the pointer
  let cells = t.cells[0..n]                 // n elements, also after a store
  for i in n { cells[i] = 0 }
}

test "a comparison of two values proves the range between them" {
  row[3] = 5
  row[4] = 6
  assert sum(3, 5) == 11 && sum(16, 16) == 0
  assert four("a range", 3).len == 4 && start("a range").len == 4
  assert words(row[4..8]) == 6 && second() == 6
}
test "a number taken or added that cannot wrap" {
  row[3] = 5
  row[4] = 6
  assert last(row[..5]) == 6 && last(row[..0]) == 0
  assert before(row, 4) == 5 && before(row[..4], 4) == 5
  assert all_but_last(row).len == 15 && all_but_last(row[..0]).len == 0
  assert four_at(row, 12).len == 4 && four_of(12).len == 4
}
test "a table as long as a field says" {
  row[4] = 6
  row[5] = 7
  table.clear()
  assert row[4] == 0 && row[5] == 7
}
```

Loops and a `return` with a condition say as much, so an index loop over a slice has no check of its own:

```ents
data word = mut [3:u8, 1, 2]

func add(s: []mut u8, n: u8) {
  for k in s.len { s[k] += n }              // k < s.len
}
func first_above(s: []u8, n: u8) -> u32 {
  let i: u32 = 0
  while i < s.len {
    return i when s[i] > n                  // i < s.len, until the step
    i += 1
  }
  return i                                  // and here i >= s.len
}
func at_or(s: []u8, i: u32, other: u8) -> u8 {
  return s[i] when i < s.len
  return other
}
func halved(s: []u8, n: u32) -> []u8 {
  while n > s.len { n /= 2 }
  return s[..n]                             // the loop ended, so n <= s.len
}
func first(s: []u8) -> u8 {
  assert s.len > 0
  return s[0]
}
func total(s: []u8) -> (sum: u32) {
  sum = 0
  let i: u32 = 0
  while i < s.len {
    if s[i] == 2 {
      i += 1
      continue                              // goes to the next pass
    }
    sum += s[i]                             // so i is as it was compared
    i += 1
  }
}

test "what a loop or a return compares proves an index" {
  add(word, 1)
  assert first_above(word, 1) == 0 && first_above(word, 9) == 3
  assert at_or(word, 2, 0) == 3 && at_or(word, 3, 7) == 7
  assert halved(word, 9).len == 2 && first(word) == 4
  assert total(word) == 7
}
```

```ents
data row = mut [0:u8; 16]

func later(from: u32, end: u32) -> []mut u8 {
  assert from <= end && end <= row.len
  from += 1                                 // it may pass end now
  return row[from..end]
}
func through(a: u32, b: u32, c: u32) -> []mut u8 {
  assert a <= b && b <= c && c <= row.len
  return row[a..c]                          // a and c were not compared
}
func wraps(s: []u8, at: u32) -> []u8 {
  assert at + 4 <= s.len
  return s[at..at + 4]                      // at may be 0xFFFFFFFF, and at + 4 3
}
func stepped(s: []mut u8, i: u32) {
  while i < s.len {
    i += 1
    s[i] = 0                                // it may be s.len now
  }
}
func shrunk(s: []mut u8) {
  for k in s.len {
    s[k] = 0                                // a later pass has another s
    s = s[..1] ?? s
  }
}
func left(s: []u8, n: u32) -> []u8 {
  while n > s.len {
    break when n == 9                       // leaves with n > s.len
    n /= 2
  }
  return s[..n]
}
func end(s: []u8, i: u32) -> u8 {
  assert i <= s.len
  return s[i]                               // i may be s.len
}
func second_last(v: []u8) -> u8 {
  assert v.len > 0
  return v[v.len - 2]                       // v.len may be 1, and 1 - 2 wraps
}
func below(v: []u8, n: u32) -> u8 {
  assert n <= v.len
  return v[n - 1]                           // n may be 0
}
func next(s: []u8, i: u32) -> u8 {
  assert i <= 1000 && i + 1 < s.len
  return s[i]                               // i + 1 was compared, and i is another sum
}
func narrow(v: []u8, n: u8) -> u8 {
  assert n > 0 && n <= v.len
  return v[n - 1]                           // a u8 less 1 wraps at 8 bits: n as u32 - 1
}
```

```errors
'from' and 'end' were compared, but 'from' is assigned on line 5: compare them again before this range
cannot assign ?[]mut u8 to []mut u8
cannot assign ?[]u8 to []u8
'i' and 's.len' were compared, but 'i' is assigned on line 18: compare them again before this index
'k' and 's.len' were compared, but the loop on line 23 assigns 's.len': compare them again before this index
cannot assign ?[]u8 to []u8
runtime index on []u8 requires 'if let' or '??'
runtime index on []u8 requires 'if let' or '??'
runtime index on []u8 requires 'if let' or '??'
runtime index on []u8 requires 'if let' or '??'
runtime index on []u8 requires 'if let' or '??'
```

Nothing else narrows: a signed variable, a field or an element in memory (`p.at < 12`, `ids[1] < 12`), a global or a part of one, and a comparison with a value that has no range. What lies in memory and a global aren't narrowed since a call, or a write through any pointer that reaches it, could change them between the comparison and the use: copy one to a local before the comparison (`let i = row.n`) and compare that. (An unsigned field or element in memory has facts all the same: after `assert p.at < 12`, `buf[p.at]` is proven up to the next write to memory or call, and only where a `u32#12` is wanted does `p.at` need the local.) A signed number may be negative: cast it before the comparison to the unsigned type of its width (`let i = s as u32` for an `i32`, `as u64` for an `i64`), which makes a negative one too large, and compare that with a number of that type. An error at a use that the comparison would have proven of a variable says so, up to a write that may be of the place, and writes out the `let` where it is sure to fit. A range bounds from above only, so `assert n > 0` gives `n - 1` no range. It is a fact all the same: `n - 1` is then below all that `n` is at most, which proves an index or a range (**A sum that cannot wrap**, above), and gives nothing a type. A comparison of an optional with `none` narrows by the same rule, to its plain form ([2.5](#25-pointer-types)). A `let` that copies a ranged field is a variable of the plain type, narrowed to the field's range, and narrows further like any variable: with `len: u32#(n + 1)`, `let i = b.len` and then `return false when i >= n` leaves `i` a `u32#n` ([Generic types with value parameters](#generic-types-with-value-parameters)).

**How long it lasts.** What a comparison says of a value is so when it runs, and what a `let` gives is so when it is given, so each lasts up to the first write that can have run since. A variable is written where it is the root of an assignment's target that assigns it or a part of it (`x = v`, `x += v`, `t.0 = v`), a name in a pattern that is assigned (`(i, j) = ...` assigns `i` and `j`), or where the code names, as a callee, a method or a comptime argument, a nested function that writes it ([Nested Functions](#nested-functions)). What the assignment computes is read before it, so `x = buf[x]` reads a narrowed `x`; from the end of the assignment on, `x` is of its declared type again, also after the block the assignment is in, or the branch, where that can go on there. What can have run since is what the order the code runs in says:

- `return v when c` runs `c` before `v`, so a write in `c` has run, and `v` is read after it: with `g` a nested function that writes `x`, `return x when g()` reads a plain `x`;
- of the branches of an `if` only one runs, so a write in one ends nothing in the others: after `assert b < 16`, `if c { b += 20 } else { return row[b] }` has no check in its `else`, and after the `if` `b` is a plain `u32`;
- a branch that always leaves, by a `return`, `break`, `continue` or `unreachable`, never goes on to the code after it, so a write in it ends nothing there: after `assert x < 12`, `if c { x += 100  return }` leaves `buf[x]` proven. The write counts in the rest of the branch and where the branch goes: for a `continue` the next pass, and for a `break` what is after the loop or the `do`;
- a loop runs its body again, so a write anywhere in it that a later pass can follow can have run since a comparison made before it, the one a `for` makes where it starts among them: after `return when x >= 12`, `loop { buf[x] = 1  x += 1 }` is refused. A comparison in the body is made again on each pass, and a `while`'s condition before each, so only what is written after it counts: in `loop { m += k  break when m >= 12  buf[m] = 1 }`, `m` is narrowed at `buf[m]`, and in `while i < s.len { s[i] = 0  i += 1 }`, `s[i]` is proven. A repeat `[v; N]` computes `v` N times, and is a loop of its own;
- a nested function may be called after any write, and a deferred call runs at the end of its block ([Defer](#defer)): in either, what was compared outside it holds only where nothing the comparison covers writes it at all. And a block's nested functions, where one of them writes the variable, count as written at the first nested function of the block, even one declared before the one that writes it.

What a comparison covers starts with the conditions it is in, since code later in a condition runs after it: for a branch, its own condition and the conditions before it in the chain; for the rest of a block, the guard's condition or the whole `if`. So the loop that tests, indexes and then steps, `loop { break when i >= buf.len  buf[i] = 1  i += 1 }`, is proven, as the `while` is, and so is a step known only at run time, `m += k`, after the index. Where the program's own logic keeps an index in range, say so this way, or with an `assert`, which traps where it does not, rather than with an `if let` that has no `else`, which skips the write silently.

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32)

func a(x: i32) -> u8 {
  return 0 when x < 0 || x >= 12
  return buf[x]
}
func b(c: *Cursor) -> u8 {
  return 0 when c.at >= 12
  buf[0] = 1                     // a write to memory, which may be to c.at
  return buf[c.at]
}
func c(x: u32, n: u32) -> u8 {
  return 0 when x >= n
  return buf[x]
}
func d(x: u32) -> u8 {
  assert x < 12
  x += 1
  return buf[x]                  // assigned since the assert
}
func e(x: u32) -> u8 {
  return 0 when x >= 12
  let v = buf[x]                 // before the assignment: proven
  x = v
  return buf[x]                  // after it: x is a plain u32 again
}
func f(x: u32, c: bool) -> u8 {
  return 0 when x >= 12
  if c { x = 50 }
  return buf[x]                  // after an assignment in a branch, too
}
func g(x: u32) {
  return when x >= 12
  loop {
    buf[x] = 1                   // the loop assigns x: a later pass reads it
    x += 1
  }
}
func keep(v: u8) {}
func h(x: u32) {
  return when x >= 12
  defer keep(buf[x])             // runs at the end, after the assignment
  x = 50
}
func k(x: u32, m: u32) -> u8 {
  let i = x % 12
  i = m
  return buf[i]                  // after the assignment: a plain u32
}
func m(x: u32) -> u8 {
  func move() -> bool {
    x = 50
    return true
  }
  assert x < 12
  return buf[x] when move()      // move() runs first
  return 0
}
func n(x: u32) -> u8 {
  func at(y: u32#12) -> u8 {
    x = 50
    return buf[y]
  }
  assert x < 12
  return [at(x); 2][1]           // the second at(x) reads x after the first
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
writing to an element needs an index known to be in range
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
argument 1: cannot assign u32 to u32#12
```

A bound taken from another value is the one of the moment of the comparison. It is as good as the value's range is there, and ends, as any, where the variable it is about is assigned:

```ents
data xs = mut [0:u32; 10]
type Row = (n: u32)
data row = mut Row(0)
global total: u32 = 0

func a(i: u32, count: u32) {
  assert count <= 10
  count = 5000
  assert i < count               // count is a plain u32 again
  xs[i] = 1
}
func b(i: u32, count: u32) {
  func grow() -> bool {
    count = 5000
    return true
  }
  assert count <= 10 && grow() && i < count    // grow() runs between the two
  xs[i] = 1
}
func c(i: u32, n: u32#11) {
  assert i < n
  i += 1                         // i was assigned: n's range says nothing of it
  xs[i] = 1
}
func d(i: u32, count: u32) {
  assert i < count && count <= 10    // i first: count may be anything there
  xs[i] = 1
}
func ten(i: u32#10) -> u32 => xs[i]
func e() -> u32 {
  assert row.n < 10              // a field in memory: an index, and no u32#10
  return xs[row.n] + ten(row.n)
}
func f() -> u32 {
  assert total < 10              // a global
  return xs[total]
}
func g(ids: *[4]u32) -> u32 {
  assert ids[1] < 10             // an element in memory, which the write may be to
  xs[0] = 1
  return xs[ids[1]]
}
func h(s: i32) -> u32 {
  assert s < 10                  // a signed variable, which may be negative
  return xs[s]
}
```

```errors
writing to an element needs an index known to be in range
writing to an element needs an index known to be in range
writing to an element needs an index known to be in range
writing to an element needs an index known to be in range
cannot assign u32 to u32#10: a comparison doesn't narrow row.n, a field in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison (let n = row.n), and compare that
a comparison doesn't narrow 'total', a global, since a call could change it: copy it to a local before the comparison (let i = total), and compare that
runtime index on *mut [10]u32 requires 'if let' or '??'
a comparison doesn't narrow 's', of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let i = s as u32), and compare that with a u32
```

An assignment in a later operand of the condition, in an earlier condition of the chain, or through a pattern counts as well:

```ents
data buf = [1:u32, 2, 3, 4]

func c1(i: u32) -> u32 {
  if i < 4 && (if true { i = 100000
    true } else { false }) {
    return buf[i]                // i was assigned after the comparison ran
  }
  return 0
}
func c2(i: u32) -> u32 {
  if i >= 4 || (if true { i = 100000
    false } else { true }) { return 0 }
  return buf[i]                  // the guard's condition is part of the region
}
func c3(i: u32) -> u32 {
  if i >= 4 || (if true { i = 100000
    false } else { true }) {
    return 0
  } else {
    return buf[i]                // so is every condition before an else
  }
}
func s(i: u32) -> u32 {
  let j: u32 = 0
  if i < 4 {
    (i, j) = (100000, 0)
    return buf[i]
  }
  return j
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
```

A loop proves its indexes where its comparison comes before them and its step after them:

```ents
data buf = mut [0:u8; 12]

func ones() {
  for i in buf.len { buf[i] = 1 }        // i is a u32#12
}
func thirds() {
  for k in 4 { buf[k * 3] = 3 }          // k * 3 is a u32#10
}
func marks(step: u32) {
  let m: u32 = 0
  loop {
    break when m >= buf.len
    buf[m] = 4                           // before m's next assignment
    m += step
  }
}

test "each index is proven" {
  ones()
  thirds()
  assert buf[9] == 3 && buf[10] == 1
  marks(5)
  assert buf[5] == 4 && buf[10] == 4 && buf[11] == 1
}
```

A range is an upper bound only, so `m - 1` has none, even where `m` is known to be from 1 to 12. To index a table from 0 by a number counted from 1, move the number first and then compare it; a 0 wraps to the largest `u32` and fails the same comparison:

```ents
data days = [31:u8, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]

// The days of month m, from 1 to 12, or 0 for no such month.
func days_in(m: u32) -> u8 {
  let i = m - 1                  // a month of 0 wraps to 4294967295
  return 0 when i >= days.len
  return days[i]                 // i is a u32#12
}

test "a number counted from 1 is moved to 0, then compared" {
  assert days_in(1) == 31
  assert days_in(2) == 28
  assert days_in(0) == 0
  assert days_in(13) == 0
}
```

<!-- spec:end -->

**At the host's edge.** A range in what the host gives, an export's parameter, a host import's result, an imported global or a value the host writes in an exported global, is a promise the host keeps, and one in memory behind a pointer is a promise both sides keep; nothing checks either ([What the host sees](#what-the-host-sees)): to take a value the host can't vouch for, take the plain type and narrow it. A module built with `--check-host` checks the range of an export's parameter and of a host import's result where it comes in, and traps where the host broke it.

**A cast is a promise.** `x as u32#N` gives `x` the range with no check: it is how a program states a fact the compiler cannot see. One it can see needs none: `lib/fixedvec.ents` takes `v.len - 1` for a `u32#n` after `assert v.len > 0`, with `v.len` a `u32#(n + 1)`. A value outside the range is then used as if it were in it, and an index proven by it reads or writes past the array unchecked. **Only `encantis test` checks it:** there the cast traps, and the report names its type and place ([12.5](#125-running-tests)). A constant is known when the program is compiled, so a wrong promise about one is an error in every build: `9 as u32#4` is `cannot cast 9 to u32#4: it is 9, not below 4`. In a generic a number of it is such a constant in each instance, and the generic is refused where it is declared for a cast that no number makes right, as `n as u32#n`. Where the fact is not certain, compare instead, and let narrowing give the range.

**Memory is typed, so a range in it holds.** A `*mut u32#8` takes only `u32#8` values (a `*mut u32#4` is no `*mut u32`, [Every Implicit Conversion](#every-implicit-conversion)), so a ranged field read through a pointer (`h.players`, with `players: u32#8`) has its range, and proves an index or bounds a fill as any ranged value does, with no check where it is loaded. What can put another value there is a pointer cast (`arena as *Header` over memory written as plain `u32`s, or an address made from a number) or the host: the cast is where the program takes the memory on trust, as `x as u32#N` takes a value, and the host keeps the ranges in what it shares ([What the host sees](#what-the-host-sees)).

### 2.3 Value vs Reference Types

Encantis has a simple rule: **`*` means pointer, `[]` means slice — both are references. Everything else is a value**.

| Category       | Types                               | Semantics               |
|----------------|-------------------------------------|-------------------------|
| **Values**     | primitives, tuples, structs, `[N]T` | held in registers; passed and assigned by copying |
| **References** | `*T`, `*[N]T`, `*[!]T`, `[*]T`, `[]T`, and their `?` forms | an address (and a slice's length) held in registers, pointing at memory |

`[N]T` has brackets but is a value: `N` is a compile-time constant, so the compiler knows how many wasm values it takes. A reference is reached through an address in linear memory.

A parameter is a variable of its function. Assigning to it, or to a field or element of it, changes the function's copy and nothing of the caller's; writing through a reference changes the memory it points at, which the caller sees:

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

data origin: *mut Point = mut (0, 0)

func moved(p: Point) -> Point {
  p.x += 1                       // the function's own copy
  return p
}
func move(p: *mut Point) {
  p.x += 1                       // the memory p points at
}

test "a value is copied, a reference shares" {
  let p = Point(1, 2)
  let q = moved(p)
  assert p.x == 1 && q.x == 2
  move(origin)
  move(origin)
  assert origin.x == 2
}
```

<!-- spec:end -->

### 2.4 Fixed Arrays (Value Type)

`[N]T` is N elements of `T`, held by value: like a tuple, it is N times the wasm values of `T` (`[4]u8` is four `i32`s, `[2]u128` four `i64`s), in no memory. It is copied when it is passed, returned or assigned.

**Lengths.** A length is a compile-time constant: a number, a `def` (`def size = 64` makes `[size]u8` and `*mut [size]u8` types), a comptime value parameter ([8.7](#87-comptime-value-parameters)), `sizeof` of a type ([10.4](#104-sizes)), the `.len` of a `*[N]T`, of `data` (declared above the type or below it), or of a range of it with constant bounds (`table[1..3].len`), a cast of a constant (`[4 as u32]u8`), or arithmetic on these, `[k * 2]u8`, `[sizeof(Pt) * 4]u8`. In a signature, a length reads the function's comptime parameters and none of its others: beside `p: *[4]u32`, a parameter `q: *[p.len]u32` is `array length must be a compile-time constant` (in the body, `*[p.len]u32` is a `*[4]u32`). The type has the number in it: `[2 + 2]u8` is `[4]u8`. A length is computed as any constant is, and means the same number there as in a body: each step is exact and has to fit its type ([4.1](#constants-do-not-wrap)). `sizeof(u32)` is a `u32`, so `[sizeof(u32) - 9]u8` is `-5 does not fit u32`, and `[(200:u8) + 100]u8` is `300 does not fit u8`, where `[(200:u16) + 100]u8` is a `[300]u8`. A number in a signed type may be negative on the way: `[(sizeof(u32) as i32) - 9 + 10]u8` is a `[5]u8`. So may one with no type, `[4 - 9 + 10]u8`. What a cast makes is a value of its type: `[300 as u8]u8` is a `[44]u8`. A range bound (`u32#(n + 1)`, [2.1](#ranged-integers)), an argument of a generic type (`Buf(n - 1, u8)`) and the count of a repeat (`[x; n - 1]`) are such constants too. The argument then has to fit its parameter's type: with `comptime n: u32`, `Buf((200:u16) + 100, u8)` is the type `Buf(300, u8)`. A number with a radix prefix is a length too, `[0x10]u8` is sixteen bytes. A length is at least 0 (`[0]u8` holds nothing; `array length cannot be negative: it is -1`), an integer (`array length must be an integer: it is float(2)`) and at most 4294967295 (`*[4294967296]u8` is `array length 4294967296 is too large: an array has at most 4294967295 elements`), and an array, wherever it is (in registers, in memory or behind a pointer), has at most 4294967295 bytes: `sizeof` of an array is a `u32`, and so is the byte offset of every element a proven index reaches. `*[1000000000]u64` is `array [1000000000]u64 is too large: 8000000000 bytes, more than the 4294967295 a 32-bit memory addresses`. So does a struct, whose `sizeof` and field offsets are `u32`s too: `(a: [4294967295]u8, b: u8)` is `type (a: [4294967295]u8, b: u8) is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses`, where it is written. An array of fixed arrays is nested wherever it is ([Nesting](#nesting)), so `*[65536][65537]u8` is too large as well; a table of row pointers, `*[65536]*[65537]u8`, is not. A typed constant is what it is in any expression: `[300:u8]u8` is `cannot assign int(300) to u8`, and `[~0:u8]u8` is `[255]u8`. A length that divides by zero, `[64 / 0]u8`, is `array length divides by zero`, and one that shifts by a negative count, `[1 << (4 - 5)]u8`, is `shift count -1 is negative`. `[n - 1]u8` (or `[n-1]u8`) is one shorter than `[n]u8`.


**Indexing.** The elements are registers, which wasm cannot index by a run-time value, so an array held in registers is indexed only by a compile-time constant, checked against N when the program is compiled. A run-time index, a ranged one too, is an error: an array that is indexed at run time belongs in memory, behind a pointer or a slice. An element of an array variable can be assigned, `v[1] = 9`. An array that lies in memory as a field of a struct a pointer points to (`p.items`) has an address, and there it is indexed by any index as the `*[N]T` it is: see [Fixed Arrays in Place](#fixed-arrays-in-place). An array literal indexed where it is written is such an array: `[10:u32, 20, 30][i]` is `dynamic index on an array literal — its elements are held in registers and picked by a constant index: lay it out in memory with & to index it at run time`. Lay it out with `&`, `(&[10:u32, 20, 30])[i] ?? 0`, or name it with `data`.

**Members.** `v.len` is N, a `u32` constant, as `sizeof(T)` is ([2.5](#25-pointer-types)): `let n = v.len` makes a `u32`, `i < n` with `i: u32` compares two `u32`s, and `let b: u8 = v.len` is `cannot assign u32 to u8` (cast it, `v.len as u8`). It is no place: `v.len = 7` is `cannot assign to .len: the length of [3]u8 is a constant of its type`, also for an array that lies in memory (`p.items.len = 7`). `v.ptr` is an error: an array held by value is its elements and has no address, also where it was read out of memory (`p.*`). One that lies in memory has the address of its place, `(&p.items).ptr`. The length of a fixed array is known even when evaluating its receiver takes work. The receiver still runs. For example, `[next(), 2].len` calls `next` once and gives `2:u32`. A fill of a constant number has nothing to run and is not written: `[0:u8; 100000].len` is the one constant 100000. A place is not read, as only its type is asked for: `b.items.len` and `p.*.len` are one constant, whatever the length, and `table[next()].items.len` calls `next` and loads nothing. So a length is a constant index wherever its receiver is a variable or a part of one that is not read for it. That is a part that lies in the variable's registers: with `t: (items: [4]u8, n: u32)`, `t.items[t.items.len - 1]` is the last element of the field. It is also a field of what a local pointer points to, which lies there and is not loaded: `p.items[p.items.len - 1]` for a `p: *T`. Any other receiver is computed for what it does, and its length is no constant index: a global, one that holds a call, an element of an array in memory, or a step through a pointer that lies in memory, which is loaded (`p.q.items.len` for a `q: *T` in what `p` points to; with `let q = p.q`, `q.items.len` is a constant again).

**No address.** Since it has none, an array held in registers is not passed where a pointer or a slice is wanted: `sum(v)` with `v: [3]i32` and `sum(r: *[3]i32)` is `cannot assign [3]i32 to *[3]i32`, and `v.sum()` is `the receiver is a [3]i32, which is held in registers and has no address`; for a slice parameter both are the plain message, `receiver: cannot assign [3]u32 to []u32` for `v.total()` with `total(xs: []u32)`. An element loop needs a slice or a pointer (`cannot iterate over [3]u32`), and `==` does not compare arrays. An array literal written with `&` is laid out in memory, so `sum(&[1, 2, 3])` is fine; its elements are the pointer's elements, so `[[1, 2, 3], [4, 5, 6]]` is no `*[3]i32` (`cannot assign [3]i32 to i32`), and a string is one among them only where an element is a byte.

Fixed arrays suit small data that is read by constant positions: the limbs of a number, the channels of a colour, the coordinates of a vector.

<!-- spec:begin compile -->

```ents
type Rgba = [4]u8

func gray(c: Rgba) -> u8 => ((c[0]:u32 + c[1] + c[2]) / 3) as u8
func opaque(c: Rgba) -> Rgba {
  c[3] = 255
  return c
}

type Pixel = (at: u32, c: Rgba)
func alpha(p: Pixel) -> u8 => p.c[p.c.len - 1]     // the length of a part is a constant too

test "a fixed array is values in registers" {
  let c: Rgba = [30, 60, 90, 0]
  assert gray(c) == 60
  assert opaque(c)[3] == 255
  assert c[3] == 0
  assert c.len == 4 && sizeof(Rgba) == 4
  assert [1, 2].len == 2 && [0:u8; 8].len == 8
  assert alpha((at: 7, c: [1, 2, 3, 4])) == 4
  assert [0:u8; 100000].len == 100000              // a constant number: nothing is written
}

type Page = (used: u32, bytes: [4096]u8)
global asked: u32 = 0
func page() -> *Page {
  asked += 1
  return 1024 as *Page
}

test "a length reads nothing, and each step of it is exact" {
  assert page().bytes.len == 4096 && asked == 1   // the call, and no load
  assert sizeof([(200:u16) + 100]u8) == 300       // 300 is a u16
  assert sizeof([300 as u8]u8) == 44              // a cast gives a u8
  assert [1:u8; max((sizeof(u32) as i32) - 9, 2)].len == 2
}
```

```ents
func pick(v: [4]u8, i: u32, k: u32#4) -> u8 {
  let a = v[i]
  let b = v[k]
  let c = v[4]
  let p = v.ptr
  return 0
}
func total(v: [3]u32) -> u32 {
  let t: u32 = 0
  for x in v { t += x }
  return t
}
func sum(r: *[3]i32) -> i32 => r[0] + r[1] + r[2]
func pass(v: [3]i32) -> i32 => sum(v)
func literal() -> i32 => sum(&[1, 2, 3])
func small(v: [300]u8) -> i8 => v.len   // a u32 constant, as sizeof(T) is
def short = (4:i32) - 9
func below(p: *[sizeof(u32) - 9]u8, q: *[short]u8, r: u32#((4:u32) - 4)) {}
func wide(p: *[(200:u8) + 100]u8) {}
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
array length cannot be negative: it is -5
range bound must be at least 1: u32#0 has no values
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
index 4 out of bounds for [4]u8
cannot take .ptr of [4]u8: a fixed array held by value has no address
cannot iterate over [3]u32: use a count, a slice, or a pointer to a fixed-size array
argument 1: cannot assign [3]i32 to *[3]i32
cannot assign u32 to i8: 300 does not fit
```

```ents
type Huge = (a: [4294967295]u8, b: u8)
func big(p: *[1000000000]u64) -> u32 => 0
data huge: *[536870912]u64 = [0; 536870912]
```

```errors
type (a: [4294967295]u8, b: u8) is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
array [1000000000]u64 is too large: 8000000000 bytes, more than the 4294967295 a 32-bit memory addresses
array [536870912]u64 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

```ents
type Later = (a: Tail, b: u8)                  // measured once Tail is declared
type Tail = [4294967295]u8
```

```errors
type (a: Tail, b: u8) is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

<!-- spec:end -->

### 2.5 Pointer Types

A pointer is an address in the module's one 32-bit linear memory: one wasm `i32` in registers, 4 bytes in memory. **Address 0 is null:** no plain pointer is 0, and 0 is the none of an optional pointer ([Optional Types](#optional-types)). Every pointer type starts with `*` or a bracket form, so a reference never looks like a value. There are five, told apart by **where the extent comes from**, how many elements the pointer reaches:

| Type | Meaning | Extent | Size |
|------|---------|--------|-----:|
| `*T` | one `T`; `p.*` is it | one element | 4 B |
| `*[N]T` | N elements; `p.*` loads all N as a `[N]T` | a constant, N | 4 B |
| `[]T` | a slice: pointer and length ([2.6](#26-slices)) | the length beside it | 8 B |
| `*[!]T` | a terminated array | its first element that is zero | 4 B |
| `[*]T` | a many-pointer | none: it does not know | 4 B |

The notation is a small vocabulary: `*` an address, `[N]` a fixed extent, `[]` an extent beside it, `[*]` an unknown one, `!` a zero at the end, `?` optional and `mut` writable ([Mutability](#mutability)). Extent, mutability and optionality are independent of each other. Most programs need `*T`, `*[N]T` and `[]T`; the other two are for a representation that memory, or a host, already has. A sequence a program stores is a `[]T`, its address and its length.

How each is read:

| Type | `.len` | `.ptr` | `p[i]` | `for x in p` |
|------|--------|--------|--------|--------------|
| `*T` | — | — | `p[0]` only, as `p.*` ([4.6](#46-pointer-operations)) | — |
| `*[N]T` | N | `[*]T` | checked against N ([4.7](#47-bounds-checked-indexing)) | the N elements |
| `[]T` | at run time | `[*]T` | checked against `.len` | its elements |
| `*[!]T` | none: `cstr_len(p)` scans | `[*]T` | none: `cstr(p)` is its slice, indexed | the elements before its zero |
| `[*]T` | — | itself | not checked | — |
| `[N]T` | N | — | constant index only | — (a value, [2.4](#24-fixed-arrays-value-type)) |

`.len` is the number of elements, a `u32`. Where the type has the number (`.len` of a `*[N]T` or a `[N]T`), it is a `u32` constant, as `sizeof(T)` is ([10.4](#104-sizes)): `let n = p.len` is a `u32`, `i < p.len` compares two `u32`s, and `-> i8 => p.len` is `cannot assign u32 to i8`. Its value is known, so it sizes a type (`[p.len]u8`), bounds a range and gives an operator one (`x % p.len`, [Ranged Integers](#ranged-integers)). Where the number is known only at run time (`.len` of a slice), it is a plain `u32`. `p.len * sizeof(T)` is the bytes a `*[N]T` points at. A `*T` has no `.len` (`no field 'len' on type *u64`): `sizeof(T)` is the size of what it points at. `.ptr` is the address as a many-pointer, `[*]T`, or `[*]mut T` for a mutable pointer or slice (`.ptr` of a `*mut [N]T` is a `[*]mut T`); a `[*]T` has no `.len`. Besides these, a pointer to a struct reaches its fields (`p.x`), a pointer to a tuple its parts (`p.0`), through the one pointer ([9.6](#96-structs-and-slices-in-memory)), and a pointer to numbers has the type views `p.u8` ... `p.f64` ([4.6](#type-views)).

<!-- spec:begin compile -->

```ents
type Pair = (a: u16, b: u16)

data count = mut 0:u32
data table: *[4]u16 = [10, 20, 30, 40]
data name: *[!]u8 = "ada"
data pairs: *[2]Pair = [(1, 2), (3, 4)]
data cells = mut [1:u16, 2, 3, 4]

func bump(p: *mut u32) -> u32 {
  p.* += 1                         // .* is the u32 at p
  return p.*
}
func whole(p: *[4]u16) -> [4]u16 => p.*      // the four elements, loaded
func bytes(p: *[4]u16) -> u32 => p.len * sizeof(u16)
func peek(p: [*]u16, i: u32) -> u16 => p[i]   // no length: unchecked
func second(p: *Pair) -> u16 => p.b           // a field through the pointer
func clear(p: *mut [4]u16) {
  let w = p.ptr                                // a [*]mut u16, as p is mut
  w[0] = 0
}

test "pointers" {
  assert bump(count) == 1
  assert bump(count) == 2
  assert whole(table)[3] == 40
  assert bytes(table) == 8
  assert peek(table.ptr, 2) == 30
  assert cstr_len(name) == 3
  assert (cstr(name)[1] ?? 0) == 'd'
  assert second(&pairs[1]) == 4
  clear(cells)
  assert cells[0] == 0
}
```

<!-- spec:end -->

A pointer is read and written through with `.*` after it, never with a `*` before it as in C: `*T` is a pointer type, and a `*` before a value is a syntax error, `*p = v` and `let x = *p` being `'*p' is no dereference: write 'p.*'` (where the operand is more than a name with fields, `*get()`, the message gives no rewrite: `write '.*' after the pointer`; so for `*ptrs[i]`: the element of a many-pointer, or of a fixed array at an index known to be in range, is read as `ptrs[i].*`, and that of a slice, or of a fixed array at any other index, is taken with `if let` first, [2.5](#optional-types)). There is no `**` operator either: `a ** b` is `there is no ** operator`.

<!-- spec:begin compile -->

```ents
func get(p: *u32) -> u32 => 1 + *p
```

```errors
'*p' is no dereference: write 'p.*'
```

<!-- spec:end -->

**An address from a number.** A plain pointer (`*T`, `*[N]T`, `*[!]T`, `[*]T`, mutable or not) is an address, and making one from a number takes a cast. Use `as` for a constant (`0x100 as *u8`) or an integer of up to 32 bits (`x as *u32`). A wider integer needs `to` to drop its high bits ([2.10](#explicit-casts)). For example, `let p: *u8 = 256` is `cannot assign int(256) to *u8: an address needs an explicit cast (256 as *u8)`. A slice is never a number: `cannot assign int(0) to []u8`. Address 0 is null, so no plain pointer is 0: the compiler places no data there ([9.0](#90-data-layout)), `data x @ 0` is refused ([3.2](#32-data-declarations-data)), and a host that gives 0 for a plain pointer traps where it comes in ([9.7](#97-traps)). Nor is a 0 cast to one: `0 as *u8` is an error where the compiler knows the value, as a literal, a `def`, constant arithmetic or a comptime number in an instance ([8.4](#84-instances)). It doesn't know every constant: `(1 < 0) as *u8` and `popcnt(0:u32) as *u8` are not caught. A generic is refused where it is declared only for a 0 that no number changes, and not for each of those: `(n * 0) as *u8` is refused there, `(n ^ n) as *u8` in its instances, and `(n % 2) as *u8` in an instance whose `n` is even. As with any constant, an instance is refused for one in a branch that it doesn't take: `if n == 0 { return none }`, then `return n as *u8`, is an error for an `n` of 0. A variable is not a constant, so cast a copy there: `let k = n`, then `return k as *u8`. A cast of an integer that is 0 when it runs makes one too, and only `encantis test` checks it: there it traps, at the cast ([12.5](#125-running-tests)). Some other ways still make one, and nothing refuses or checks them yet: many-pointer arithmetic that reaches 0, `p - 1` with `p` at address 1; the `.ptr` of an empty slice, which may be 0; and a plain pointer in a global imported from the host, which is trusted to be one ([7.1](#host-imports)). A global declared with no value holds 0 until the program sets it, which `encantis test` checks ([3.3](#globals-with-no-value)). Such a pointer passes for a `?*T` as none. So a program with a pointer or slice has at least 1 page of memory: `memory 0` is refused there ([7.3](#73-memory-declarations)). Where "no pointer" is one of the values, the type is an optional, `?*T`, whose none is 0 (below). A global that is always set before it is read is declared with no value instead, `global words: [*]mut u32`.

<!-- spec:begin compile -->

```ents
data space = mut [0:u32; 4]

global words: ?[*]mut u32 = none              // a program may run without it

func setup() { words = space }                 // *mut [4]u32 to ?[*]mut u32

test "a global pointer that may be none" {
  assert words == none
  setup()
  if let w = words { w[1] = 5 }
  assert space[1] == 5
}
```

```ents
func f(x: u32) -> *u32 => x
func g() -> []u8 => 0
```

```errors
cannot assign u32 to *u32
cannot assign int(0) to []u8
```

```ents
func f() -> *u8 => 256
func g() -> *u8 => 256 as *u8
```

```errors
cannot assign int(256) to *u8: an address needs an explicit cast (256 as *u8)
```

```ents
def base = 0x40
type Rng = (state: u32)

global gen: *mut Rng = 0 as *mut Rng
global bytes: []u8 = (0 as [*]u8, 0)

func literal() -> *u8 => 0 as *u8
func computed() -> *u8 => (base - 64) as *u8
func wide() -> *u8 => (0x100000000:u64) to *u8        // its low 32 bits are 0
func at(comptime n: u32) -> *u8 => n as *u8
func first() -> *u8 => at(0)
func second() -> *u8 => at(1)
func odd(comptime n: u32) -> *u8 => (n % 2) as *u8   // 0 for some numbers, which an instance refuses
func third() -> *u8 => odd(3)
func some(comptime n: u32) -> ?*u8 {
  return none when n == 0
  return n as *u8                                    // refused for 0, though it isn't reached
}
func fourth() -> ?*u8 => some(0)
func copied(comptime n: u32) -> ?*u8 {
  return none when n == 0
  let k = n
  return k as *u8                                    // a variable: not checked
}
func fifth() -> ?*u8 => copied(0)
func runs(n: u32) -> *u8 => n as *u8                  // not checked, also where n is 0
```

```errors
cannot cast 0 to *mut Rng: a plain pointer is never 0: declare the global with no value, global gen: *mut Rng, and set it before it is read
cannot cast 0 to [*]u8: a plain pointer is never 0: use ?[*]u8 with none, or a real address such as a data cell (an empty slice is &[])
cannot cast 0 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
cannot cast (base - 64) to *u8: a plain pointer is never 0
cannot cast (0x100000000:u64) to *u8: a plain pointer is never 0
cannot cast n to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell, in at(n = 0)
cannot cast n to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell, in some(n = 0)
```

<!-- spec:end -->

**Terminated arrays.** A `*[!]T` ends at its first element that is zero, the terminator a literal is laid out with: a C string is a `*[!]u8`, and C's `argv` a `*[!]*[!]u8`. Its elements are integers (of at most 64 bits) or plain pointers, each read as one word that is zero at the end (`*[!]Rgb: the elements of a terminated array are integers or pointers, which end it where they are zero`); in a `*[!]*T` the zero element is the null address that ends it. It is **read-only**: there is no `*mut [!]T` (`*mut [!]u8 is no type: a terminated array is read-only, *[!]u8 (write a buffer, then end it with a zero)`), since a write could move its end. It has no length until one is scanned for, so it is read in two ways only:

- `for x in z` (and `for i, x in z`) reads its elements up to the zero, testing each before its pass.
- `cstr_len(z)` scans for the zero and gives the number of elements before it, a `u32`; `cstr(z)` gives the `[]T` of them, which is indexed, ranged and passed as any slice. Each call scans again: keep the slice where it is used more than once.

That there is a zero is what the type says, and nothing checks it: memory is typed and a cast is trusted. Where there is none, the loop and the scan read on through what follows, and trap where the memory ends ([9.7](#97-traps)). Only in a memory of the whole 4 GiB (65536 pages) with no zero up to its last byte do they not trap: the address wraps to 0 and they go on from there, as a loop over a slice or a `*[N]T` that reaches past the end does ([Elements](#elements)).

`z.len`, an index `z[i]`, the address of an element `&z[i]` and a range of one are errors that say which to write (`*[!]u8 has no .len: its length is found by a scan for its zero, cstr_len(z)`, `cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)`). `z.ptr` is its address as a `[*]T`, and a `*[!]T` passes where a `[*]T` is wanted. A `*[!]T` is no slice, and passing one where a `[]u8` is wanted is an error.

**Written with its pointer.** A terminated array is held as its pointer, so it is written right after the `*` that says so: `*[!]u8`, `*[!]u32`. Anywhere else (a parameter's or a field's type, an element of a slice or an array, a type argument, `sizeof`) the type without its `*` is an error that says to write it, and the type is taken as the pointer meant, so its uses say nothing more. An array of them is an array of their pointers: `*[N]*[!]T`, `[]*[!]T`.

<!-- spec:begin compile -->

```ents
data name: *[!]u8 = "ada"
data words: *[!]*[!]u8 = ["one", "two"]
data primes: *[!]u32 = [2, 3, 5, 7]

func letters(z: *[!]u8) -> (count: u32) {
  count = 0
  for _ in z { count += 1 }
}
func total(s: *[!]u32) -> (sum: u32) {
  sum = 0
  for x in s { sum += x }
}

test "terminated arrays" {
  assert letters(name) == 3 && cstr_len(name) == 3
  assert (cstr(name)[0] ?? 0) == 'a'
  let n: u32 = 0
  for w in words { n += cstr_len(w) }
  assert n == 6
  assert total(primes) == 17
  let all = cstr(primes)                          // a []u32 of 4
  assert all.len == 4
}
```

```ents
type Entry = (name: [!]u8, n: u32)
type Rgb = (r: u8, g: u8, b: u8)

func size(s: [!]u8) -> u32 => 0
func colours(z: *[!]Rgb) {}
func write(z: *mut [!]u8) {}
func at(z: *[!]u8, i: u32) -> u32 => z[i] as u32
func length(z: *[!]u8) -> u32 => z.len
```

```errors
[!]u8 is a terminated array, held as its pointer: write *[!]u8
[!]u8 is a terminated array, held as its pointer: write *[!]u8
*[!]Rgb: the elements of a terminated array are integers or pointers, which end it where they are zero
*mut [!]u8 is no type: a terminated array is read-only, *[!]u8 (write a buffer, then end it with a zero)
cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)
*[!]u8 has no .len: its length is found by a scan for its zero, cstr_len(z)
```

<!-- spec:end -->

**What a literal lays out.** A literal for a slice or a terminated array is its elements as laid out. Among the elements of a number type a string is its bytes, so `["abc", "de"]` given for a `[]u8` is laid out as `"abcde"` is, five bytes, and `["-="; 3]` six. A value known only at run time in such a literal is stored at its place, after the strings before it: in `&["abc", x]` for a `[]u8`, `x` is the fourth byte. A string given whole for a terminated array or a many-pointer of wider elements (`*[!]u16`, `[*]u16`, `[*](u8, u8)`) is its bytes as the elements, so it is a whole number of them (a string among them, in an array or a repeat, is refused as among the elements of any `*[N]T`: among elements, a string is bytes only where an element is a one-byte number (not a struct of one byte), and an array of pointers, slices or rows laid out apart takes no string as its whole value): `"abcd"` is two `u16`s, and `"abc"` is an error (`cannot assign a string of 3 bytes to *[!]u16: it is no whole number of u16 elements`).

<!-- spec:begin compile -->

```ents
data words: []u8 = ["abc", "de"]
data dashes: []u8 = ["-="; 3]

test "a literal is its elements as laid out" {
  assert words.len == 5 && dashes.len == 6
  let n: u32 = 0
  for b in words { n += b }
  assert n == 'a' as u32 + 'b' + 'c' + 'd' + 'e'
  assert dashes[5] == '='
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
data odd: *[!]u16 = "abc"
```

```errors
cannot assign a string of 3 bytes to *[!]u16: it is no whole number of u16 elements
```

<!-- spec:end -->

#### Optional Types

A pointer and a slice can be **optional**: it then holds a value or none. Address 0 is null, so none costs nothing: it is the address 0, as in C and JavaScript.

| Type | Held in registers | In memory | None is |
|------|-------------------|-----------|---------|
| `?*T` | one `i32`, as a `*T` | 4 bytes | the address 0 |
| `?[]T` | two `i32`s, as a slice | 8 bytes, as a slice | the address 0, whatever its length |

`?` is written directly before `*`, `[]`, `[*]` or a type name: `?*T`, `?*mut T`, `?*[N]T`, `?*[!]T`, `?[*]T`, `?[]T`, `?[]mut T`, `?Name`. Anything else after `?` is a syntax error: `?u32`, `?[4]u8`, `?[!]u8`, `?(*u8)`, `??*u8`. A number has no none, since every bit pattern of a `u8` is a value, and neither has a tuple, a struct or a fixed array. A name is made optional when it names a pointer or a slice: with `type P = *u8`, `?P` is a `?*u8`, and with `type Count = u32`, `?Count` is `cannot make Count optional: only a pointer or a slice has a none`. An applied generic type is made optional the same way: with `func Box(comptime T: type) -> type => *T`, `?Box(u32)` is a `?*u32`, as `?B` is for `type B = Box(u32)`. A type parameter has no none whatever it is given (`cannot make T optional`, [8.3](#83-requirements)): a generic writes `?*T` or `?[]T`.

**A plain pointer is never 0.** So a `*T` passes for a `?*T` as it is, the same word, and is present there; a `?*T` is the one word a C `T *` that may be `NULL` is, and in the C library `encantis lib` writes it is one `uint32_t`, 0 for none. A slice may still be at address 0 where it is empty, `(0, 0)`: such a `[]T` passes for a `?[]T` as none. An empty range that is proven is that slice where its start computes 0 ([4.8](#48-slicerange-syntax)). A literal, a string `""` too, is laid out above address 0, so it is present.

**None** is the literal `none`, which takes its type from where it is used: a `let` or a result of an optional type, an argument, a field, a global, an element of a literal or of `data`, the other side of `==`, or a cast, `none as ?*u8`. `0` is always a number, never none: `let p: ?*u32 = 0` is `cannot assign int(0) to ?*u32: none is written none, and 0 is a number`, and `p == 0` is `'==' cannot be applied to ?*u32 and int(0): none is written none, as in x == none`. A `none` with nothing to give it a type (`let x = none`) is `none takes its type from where it is used: give it one, as in let p: ?*u8 = none`, and one where no optional is wanted is `cannot assign none to u32: only an optional (?*T, ?[]T) has a none`. Beside other values, `none` takes the type they settle on, and has no say in it: `[none, p]` is a `[2]?*u8` for `p: ?*u8`, `if c { p } else { none }` a `?*u8`, and `choose(none, p)` calls the generic `choose` with the `T` that `p` gives ([8.2](#how-type-parameters-are-inferred)). Where that type has no none, it is refused: `if c { q } else { none }` with `q: *u8` is `cannot assign none to *u8: only an optional (?*T, ?[]T) has a none`.

- `x == none` and `x != none` ask whether it is none. Two optionals of one type compare with `==` and `!=` only: two `?*T`s are equal where they are the one address (none is 0), two `?[]T`s where both are none, whatever their lengths, or both are the same slice (its address and length, [2.6](#26-slices)). An optional compares with nothing else, and has no arithmetic.
- A plain value widens to an optional implicitly, as an argument or a result too, and keeps its bits: a `*T` passes for a `?*T`, a `[]T` for a `?[]T`. One conversion may also make it less writable: a `*mut T` passes for a `?*T`, a `[]mut T` for a `?[]T`.
- A function can return `none` for an optional result. Write `none` explicitly to start with no pointer or slice ([3.3](#33-variables)): `let p: ?*u8 = none`, `global last: ?[]u8 = none`.
- In memory, storing `none` writes zeros: a `?*T` is 4 bytes, `sizeof(?*u8) == 4`, and a `?[]T` 8. Memory that is all zeros holds nones.
- At the host boundary a `?*T` is one `i32`, 0 for none, and a `?[]T` its two; an imported global of one is read as it is. One that comes in (an exported function's parameter, an imported function's result) is checked where it is not none, as its plain form is ([9.7](#97-traps)).

<!-- spec:begin compile -->

```ents
type Entry = (key: u32, name: ?[]u8)
type Name = []u8

data entries: *[2]Entry = [(key: 1, name: none), (key: 2, name: "two")]
global last: ?[]u8 = none

func find(key: u32) -> ?[]u8 {
  for e in entries {
    return e.name when e.key == key
  }
  return none
}
func size(s: ?[]u8) -> u32 => if let x = s { x.len } else { 99 }
func cell(p: ?*u32) -> u32 => if p == none { 0 } else { 1 }
func unnamed() -> Entry => Entry(9, none)                  // the field gives none its type
func named(s: ?Name) -> u32 => if let x = s { x.len } else { 99 }
func keep(comptime T: type, x: ?[]T) -> ?[]T => x
func Box(comptime T: type) -> type => *T
func open(b: ?Box(u32)) -> u32 => if let p = b { p.* } else { 0 }   // a ?*u32
func untold() -> ?[]u8 => none
func choose(comptime T: type, c: bool, a: T, b: T) -> T => if c { a } else { b }
func kept(c: bool, p: ?*u8) -> ?*u8 {
  let q = if c { p } else { none }                         // a ?*u8, as p is
  return choose(c, q, none)                                // T = ?*u8, from q
}

test "none is written none" {
  assert open(none) == 0
  assert open(&7) == 7
  assert named("ab") == 2
  assert named(none) == 99
  assert size(keep(find(2))) == 3
  assert keep(find(1)) == none
  assert find(1) == none
  assert find(2) != none
  assert size(find(2)) == 3
  assert size(find(3)) == 99
  assert size(none) == 99
  assert size("") == 0
  assert last == none
  assert untold() == none
  assert kept(true, &5) != none
  assert kept(false, &5) == none
  assert cell(none) == 0
  assert unnamed().name == none
  assert sizeof(?*u32) == 4 && sizeof(?[]u8) == 8
}
```

```ents
func a(s: ?[]u8) -> bool => s == 0
func b(p: ?*u8) -> bool => p != 0
func c() -> ?[]u8 => 0
func d() -> u32 => none
func e() {
  let x = none
}
func f(c: bool, q: *u8) {
  let x = if c { q } else { none }
}
```

```errors
'==' cannot be applied to ?[]u8 and int(0): none is written none, as in x == none
'!=' cannot be applied to ?*u8 and int(0): none is written none, as in x != none
cannot assign int(0) to ?[]u8: none is written none, and 0 is a number
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
none takes its type from where it is used
cannot assign none to *u8: only an optional (?*T, ?[]T) has a none
```

<!-- spec:end -->

**Resolving.** An optional is used as its plain form only once it is resolved, and three things resolve one: `if let v = x { ... }`, which gives the plain value `v` in its first branch ([`if let` Bindings](#if-let-bindings)); `x ?? fallback`, which is `x`'s value, or `fallback` where `x` is none ([The `??` Operator](#the--operator)); and a comparison of a local variable with `none`, where the comparison says it is not none (below). Until then nothing is read through it: indexing it (`q[0]`), dereferencing it (`p.*`), a member of it (`p.x`, `s.len`, `s.ptr`, a type view), a range of it, a loop over it, moving it (`p + 4`) and casting it to a number are all errors (`cannot index ?*[3]i32: it may be none — resolve it with 'if let' or '??' first`). It can be compared, as above, and passed where an optional is wanted.

<!-- spec:begin compile -->

```ents
type Node = (next: ?*Node, value: u32)

data tail: *Node = (none, 30)
data head: *Node = (tail, 10)

func value_after(n: *Node) -> u32 {
  if let next = n.next {
    return next.value
  }
  return 0
}
func next_or_self(n: *Node) -> *Node => n.next ?? n

test "if let and ?? give the plain pointer" {
  assert value_after(head) == 30
  assert value_after(tail) == 0
  assert next_or_self(tail).value == 30
}
```

A comparison with `none` resolves a local variable (a parameter, a `let`, or a part of one held in registers, `t.at` or `a[1]`) wherever `x != none` must have been true, or `x == none` false. It is the one rule by which a comparison narrows a range, with the same places and the same end (**Narrowing**, [2.2](#22-primitive-types)): on the right of an `&&`, in the branch of an `if`, in the body of a `while`, in the rest of a block after `return ... when p == none`, `if p == none { ... }` that leaves, or `assert p != none`, up to the first write of `p` that can have run since. There `p` is a `*T`, read, passed and copied as any other (`let q = p` is a `*T` too), and assigning to it still takes a `?*T`. A tuple or an array read whole keeps its type: after `assert t.at != none`, `t.at` is a `*T`, and `t` is still a `(at: ?*T, ...)`. The two have the same registers, so nothing runs but the comparison:

```ents
type Node = (next: ?*Node, value: u32)

data tail: *Node = (none, 30)
data head: *Node = (tail, 10)

func value_of(n: ?*Node) -> u32 {
  return 0 when n == none
  return n.value                        // n is a *Node here
}
func total(first: ?*Node) -> (sum: u32) {
  sum = 0
  let at = first
  while at != none {
    sum += at.value
    at = at.next                        // from here on at may be none again
  }
}
func both(a: ?[]u8, b: ?[]u8) -> u32 {
  assert a != none && b != none         // none is a trap
  return a.len + b.len
}
func is_big(n: ?*Node) -> bool => n != none && n.value > 20

test "a comparison with none" {
  assert value_of(head) == 10 && value_of(none) == 0
  assert total(head) == 40
  assert both("ab", "c") == 3
  assert is_big(tail) && !is_big(head) && !is_big(none)
}
```

A global, and a field or an element in memory, are not resolved by a comparison, since a call or a write through a pointer could change them before they are read again: copy one to a local, or bind it with `if let`. After a write a comparison says nothing more:

```ents
type Node = (next: ?*Node, value: u32)

func second(n: *Node) -> u32 {
  return 0 when n.next == none
  return n.next.value
}
func moved(n: ?*Node, other: ?*Node) -> u32 {
  return 0 when n == none
  n = other
  return n.value
}
func either(a: ?*Node, b: ?*Node) -> u32 {
  return 0 when a == none && b == none
  return a.value
}
```

```errors
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. A comparison with none doesn't resolve n.next, a place in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison, and compare that
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 'n' was compared with none, but 'n' is assigned on line 9: compare it again before this
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first
```

No number is none, a plain slice has no none, and an optional is only ever equal or not to another of its type:

```ents
func f(s: ?[]u8, r: ?[]u8) -> bool {
  let a: ?[]u8 = 5
  let b: []u8 = none
  return s < r
}
func g(p: ?*u8, s: ?[]u8) {
  let q: *u8 = p
  let t: []u8 = s
  let u = s as []u8
  let n = p as u32
}
type Count = u32
func h(c: ?Count) {}
```

```errors
cannot make Count optional: only a pointer or a slice has a none
cannot assign int(5) to ?[]u8
cannot assign none to []u8
'<' cannot be applied to ?[]u8 and ?[]u8: an optional compares with == and != only
cannot assign ?*u8 to *u8: it may be none — resolve it with 'if let' or '??' first
cannot assign ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first
cannot cast ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first
cannot cast ?*u8 to u32: it may be none — resolve it with 'if let' or '??' first
```

<!-- spec:end -->

**Plain types and 0.** A plain pointer or slice is never none, and what resolves an optional takes it as well, with nothing to test: `if let q = p` always binds, `p ?? q` is `p`, and `p == none` is `false` (what `p` computes is still computed). So whether `&buf[i]` is a `*u8` or a `?*u8`, which depends on what is known of `i`, decides what is tested and never whether a program is right, wherever the address is kept, in a `let`, a tuple or a branch of an `if`. That holds for an empty slice too, also one at address 0, which is none once it is given for a `?[]T`. A range has one corner of its own: an empty one that would start at address 0 is kept from there where it is tested, and not where it is proven, so given for a `?[]T` the first is there and the second none ([4.8](#48-slicerange-syntax)). Any other type is refused: `n == none` for an `n: u32` is `'==' cannot be applied to u32 and none: u32 is no optional, and is never none`. A plain pointer must be given a value, including when it is returned as a field of a tuple.

#### Mutability

A pointer is **read-only** unless it is written with `mut`, and so is a slice and a many-pointer:

| Read-only | Writable | |
|-----------|----------|-|
| `*T` | `*mut T` | one `T` |
| `*[N]T` | `*mut [N]T` | N elements (and every other array pointer: `*mut [!]T`, `*mut [N][M]T`, ...) |
| `[*]T` | `[*]mut T` | a many-pointer |
| `[]T` | `[]mut T` | a slice |

Only a `mut` one is written through: with `p` read-only, an assignment to `p.*`, to an element `p[i]`, to a field `p.x`, or through the address `&p[i]` of an element is `cannot write through const pointer — use *mut for mutable access`. A mutable pointer passes where a read-only one of the same type is wanted (the same holds for a slice and a many-pointer, and a `*mut [N]T` becomes a `[]mut T` or a `[]T`), and never the other way round. So a function takes a read-only pointer or slice unless it writes, and then any caller can pass what it has.

`mut` belongs to one pointer: in `*mut *u8` the pointer that is pointed at can be replaced (`p.* = q`), but the byte it points at cannot be written (`p.*.* = 1` is refused). The other way round, a read-only pointer reads a mutable pointer, and that one is written through: with `p: **mut u8`, `p.*.* = 1` writes the byte and `p.* = q` is refused; with `h: *Heap`, whose field `items` is a `[*]mut u32`, `h.items[i] = x` writes an element and `h.items = q` is refused. A `data` without `mut` is read-only, and so is a literal: writable memory is a `data` written with `mut` (only `data` declares a writable cell) or memory a program allocates ([The `mut` Keyword on Literals](#the-mut-keyword-on-literals)). A cast between pointer types converts the address, and the type it gives may be `mut` (`p as *mut u8`); a slice is not cast (`cannot cast []u8 to []mut u8`). `mut` is written after `*`, `[]` and `[*]` only. After the brackets of a fixed array or a framing, as in `[3]mut u8` or `*[3]mut u8`, it is a syntax error, `[3]mut u8 is no type: mut is written after *, [] or [*], as in *mut [3]u8`: an array is as writable as the place it is in. `^T` is no type either (a syntax error).

<!-- spec:begin compile -->

```ents
data buf = mut [0:u8; 4]
data text = "hi"
data ab = mut "ab"

func size(msg: []u8) -> u32 => msg.len        // reads only: a const slice
func put(dst: []mut u8, v: u8) -> bool {       // writes: a mutable slice
  if let p = &dst[0] {
    p.* = v
    return true
  }
  return false
}

test "a mutable pointer passes where a const one is wanted" {
  assert size(buf) == 4
  assert put(buf, 7)
  assert buf[0] == 7
  assert size(text) == 2
  assert put(ab, 1)
}
```

```ents
type Heap = (len: u32, items: [*]mut u32)

data cells = mut [0:u32; 4]
data heap: *mut Heap = mut (0, cells)

func clear_top(h: *Heap) { h.items[3] = 0 }    // h is read-only; h.items is not

test "mut belongs to one pointer" {
  cells[3] = 9
  clear_top(heap)
  assert cells[3] == 0
}
```

```ents
data text = "hi"

func put(dst: []mut u8, v: u8) -> bool => false
func a() -> bool => put(text, 1)
func b() -> bool => put("hi", 1)
func c(p: *u8) { p.* = 1 }
func d(p: *u8) -> *mut u8 => p
func e(p: *mut *u8) { p.*.* = 1 }
```

```errors
argument 1: cannot assign *[2]u8 to []mut u8
argument 1: a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "hi"`, and use its name
cannot write through const pointer — use *mut for mutable access
cannot assign *u8 to *mut u8
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: *[3]mut u8) { p[0] = 1 }
```

```errors
[3]mut u8 is no type: mut is written after *, [] or [*], as in *mut [3]u8
```

```ents
export func f(p: ^u8) -> u8 => 0
```

```errors
Line 1, col 18
```

<!-- spec:end -->

#### Nesting

A pointer can point at any type that lies in memory: `*[]T` points at a slice (its pointer and length, 8 bytes), `**T` at a pointer, `*[N]Point` at N structs. An array of arrays is **nested**: `[N][M]T` is N arrays of M elements, laid out one after another, N × M elements with no pointers between them, wherever it is (in registers, in memory, behind a pointer or a slice). So `*[N][M]T` points at N × M elements, `[][M]T` is a slice of rows of M, and `[*][M]T` steps a row at a time. A table of rows that lie apart is written as one, an array of pointers: `*[N]*[M]T`, `[]*[!]u8`.

Indexing is uniform: `xs[i]` is always the element's value, and `&xs[i]` its address.

- `m[i]` of a `*[N][M]T` is row `i`, a `[M]T` value, checked against N as any index is ([4.7](#47-bounds-checked-indexing)). Read whole (`let r = m[i]`, an argument, a `return`), it is loaded into registers.
- A row lies in memory, so it is reached through its address wherever it is indexed at run time, ranged, looped over or given to `&`, as any fixed array in memory is ([Fixed Arrays in Place](#fixed-arrays-in-place)): `m[i][j]` reads one element and nothing else is loaded. `&m[i]` is the row's address, a `*[M]T` (a `*mut [M]T` in a mutable one, optional where `i` isn't proven). Where the row index is proven, `m[1][j] ?? 0` checks `j` as any index; where it isn't, take the row's address first, `if let r = &m[i] { r[j] ?? 0 }`.
- `m[i][j] = v` writes one element, `m[i] = r` copies the M elements of the row value `r` into row `i`, and both need a mutable pointer.
- `m.len` is N and `m[i].len` is M. `sizeof([N][M]T)` is `N × M × sizeof(T)`, and `m.*` loads all of it as a `[N][M]T`.
- `for row in m` binds each row by value, a `[M]T`; `for &row in m` binds the address of each, a `*[M]T`, so `for &row in m { for x in row { ... } }` walks the cells ([Element Addresses](#element-addresses)).
- A range copy or fill of a nested array copies or fills its elements: `m[..] = n[..]` copies N rows, and a fill takes a row value.
- A literal of rows is laid out whole: `data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]` is six `i32`s.

<!-- spec:begin compile -->

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]   // six i32s, row after row
data rows: [][2]i32 = [[7, 1], [3, 4], [5, 6]]   // a slice of three rows of two
data board = mut [[0:i32; 3]; 2]                 // a *mut [2][3]i32, zeros
data words: *[2]*[!]u8 = ["one", "three"]        // a table: two pointers

func cell(i: u32#2, j: u32#3) -> i32 => grid[i][j]
func row_sum(i: u32) -> i32 => if let r = &grid[i] { r[0] + r[1] + r[2] } else { 0 }
func second(i: u32) -> i32 => if let r = rows[i] { r[1] } else { -1 }
func total(m: *[2][3]i32) -> (sum: i32) {
  sum = 0
  for row in m {                                 // each row, a [3]i32 value
    sum += row[0] + row[1] + row[2]
  }
}

test "an array of arrays is nested" {
  assert cell(1, 2) == 5
  assert row_sum(0) == 10
  assert row_sum(5) == 0
  assert second(1) == 4
  assert second(3) == -1
  assert total(grid) == 22
  assert grid.len == 2 && grid[1].len == 3 && sizeof([2][3]i32) == 24
  assert ((&grid[1][0]) as u32) - (grid as u32) == 12      // row 1 is 12 bytes on
  board[0][2] = 4
  board[1] = [9, 9, 9]
  assert board[0][2] == 4 && board[1][0] == 9
  assert total(board) == 31                      // a mutable one is read as one
  assert cstr_len(words[1]) == 5
}
```

<!-- spec:end -->

A generic type that puts a type parameter behind a pointer puts a fixed array there in place too: `Vec([3]i32)` holds rows of three ([8.5](#85-generic-types)).

### 2.6 Slices

`[]T` is a pointer and a length, `(ptr: [*]T, len: u32)`: two `i32`s in registers, and 8 bytes in memory, the pointer and then the length. It is the standard way to pass data whose length is known only when the program runs. `[]mut T` is the one that can be written through ([Mutability](#mutability)).

- `s.ptr` is the pointer, a `[*]T` (a `[*]mut T` for a `[]mut T`), and `s.len` the number of elements, a `u32`.
- A `*[N]T` becomes a slice of its N elements wherever a slice is wanted, and so does a string or an array literal; a range `p[a..b]` is a slice of part of an array or of another slice ([4.8](#48-slicerange-syntax)).
- A tuple of a pointer and a length is a slice wherever a slice is wanted: `(p, n)`, or `(ptr: p, len: n)` in either order. A many-pointer alone is not a slice, since it has no length (`cannot assign [*]u32 to []u32`), nor is a `*[!]T` until its length is scanned, `cstr(z)`, nor any number. A length given this way, or by an assignment (`s.len = n`), is taken on trust ([9.4](#94-slice-construction)).
- The length is known only at run time, so an index into a slice, a constant one too, is in range only where a comparison with the length says so: `for k in s.len { s[k] = 0 }`, or `s[i]` after `assert i < s.len` ([4.7](#47-bounds-checked-indexing)). Any other element read is checked against `.len` and resolved with `if let` or `??`, and is written through its address, `if let p = &s[i] { p.* = v }`.
- `for x in s` loads each element in turn, and `for i, x in s` gives its index too ([5.2](#52-loops)).
- A slice is a value: passing or assigning one copies the pointer and the length, and the elements are shared. Writing through a `[]mut T` changes the memory every slice of it sees.

<!-- spec:begin compile -->

```ents
data primes = [2:u32, 3, 5, 7, 11]
data scratch = mut [1:u32, 2, 3]

func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}
func at(xs: []u32, i: u32) -> u32 => xs[i] ?? 0
func make(p: [*]u32, n: u32) -> []u32 => (p, n)
func double(xs: []mut u32) {
  for &p in xs { p.* *= 2 }
}

test "a slice is a pointer and a length" {
  assert sum(primes) == 28
  assert sum(primes[1..3]) == 8
  let s = make(primes.ptr, 2)
  assert s.len == 2
  assert at(s, 1) == 3
  assert at(s, 2) == 0
  double(scratch)
  assert sum(scratch) == 12
}
```

```ents
func make(p: [*]u32) -> []u32 => p
func first(xs: []u32) -> u32 => xs[0]
```

```errors
cannot assign [*]u32 to []u32
index 0 on []u32 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

<!-- spec:end -->

#### Static Memory Allocation

The memory a slice views is laid out by `data` ([3.2](#32-data-declarations-data)), by a literal given where a slice is wanted ([1.5](#array-literals)), which is constant, or allocated by the program ([13.4](#134-stack-a-bump-allocator)). `data` names a pointer to its literal, a `*[N]T` or, with `mut`, a `*mut [N]T`, and that becomes a `[]T` or a `[]mut T` wherever one is wanted ([9.5](#95-array-type-conversions)):

<!-- spec:begin compile -->

```ents
data table = [1:u64, 2, 3, 4]          // table: *[4]u64 (const)
data key = x"9d61b19deffd5a60"          // key: *[8]u8 (const)
data buf = mut [0:u8; 1024]             // buf: *mut [1024]u8 (mutable, its own)

func sum(xs: []u64) -> (total: u64) {
  total = 0
  for x in xs { total += x }
}

test "data is viewed as slices" {
  assert sum(table) == 10
  assert sum(table[2..]) == 7
  assert key.len == 8 && buf.len == 1024
}
```

<!-- spec:end -->

### 2.7 Tuple Types

A tuple is values of any types, by position: `(i32, i32)` is a pair of `i32`s, `(u8, f64, bool)` three values of three types.

- `()` is void, the empty tuple: the type of a function with no result. Written as an expression it is the one value of that type, which takes no register: `return ()` is a bare `return`, and `func f() => ()` is a function with no result.
- `(x)` is grouping, not a tuple — the type is just `x`.
- `(x, y, ...)` is a tuple, of two or more parts.

Grouping holds wherever a type is written: after a colon, in a `type` declaration, in a cast, as a type argument, and as the type a constructor call names, so `x: (u32)` takes a `u32` and `(Point)(1.0, 2.0)` is `Point(1.0, 2.0)`. A field with a name makes a struct of one field: `(v: f64)`, and so does a literal, `(v: 41)`, while `(41)` is the number 41. After `->` the parentheses list the results: `-> (u32)` and `-> (n: u32)` each give one `u32`, `-> (q: i32, r: i32)` two fields of a struct, and `-> ((q: i32, r: i32))` one result that is a struct.

A tuple is held as its parts, each in registers of its own: no memory, no pointer. A tuple of tuples is all their parts, and a function's results are a tuple returned as several wasm results. `t.0`, `t.1`, ... reach the parts, and chain, `t.0.1`; a position past the last is `invalid tuple index`. A tuple literal is written the same way, `(a, b)`, and its parts take their types from where it is used, or their defaults ([3.3](#33-variables)). Two tuple types are one type when their parts are, in order. A struct passes for the unnamed tuple of its parts: its names drop ([Structural Coercion](#structural-coercion)).

<!-- spec:begin compile -->

```ents
type Fe = (u64, u64, u64, u64, u64)

func fe_zero() -> Fe => (0, 0, 0, 0, 0)

func fe_add(a: Fe, b: Fe) -> Fe => (
  a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3, a.4 + b.4
)

test "a tuple is its values" {
  let one: Fe = (1, 0, 0, 0, 2)
  let two = fe_add(one, one)
  assert two.0 == 2 && two.4 == 4
  assert fe_add(fe_zero(), one).4 == 2
}
```

<!-- spec:end -->

Tuples and fixed arrays `[N]T` are both values held in registers. A tuple's parts may have different types, and names (it is then a struct); an array's elements have one type and are reached by a constant index, `v[k]` — by a run-time index only through a pointer or a slice, in memory ([2.4](#24-fixed-arrays-value-type)). Neither converts to the other ([2.1](#21-unified-value-model)).

### 2.8 Struct Types

A struct is a tuple whose fields have names, written with the same parentheses:

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)
type Rect = (origin: Point, size: (w: f32, h: f32))
type Color = (r: u8, g: u8, b: u8, a: u8)
```

<!-- spec:end -->

A struct is held as its fields, in registers, in the order they are declared ([9.3](#93-wasm-type-mapping)); in memory they lie one after another, with no padding ([9.6](#96-structs-and-slices-in-memory)), unless it is declared `extern`, which lays it out as C does ([C Layout](#c-layout-extern)). Its fields keep their positions, so `p.0` is `p.x`. A field name is written once: `(x: i32, x: i64)` is `field 'x' is declared twice`, at the second, as nothing would name that field. Struct types are structural: two struct types with the same field names and types in the same order are one type, whatever they are called ([2.11](#211-type-names)), and a value of one is never converted to another (`(x: i8, y: i8)` is no `(x: i32, y: i32)`, [9.2](#structural-coercion)): build the other from the fields. A struct is the unnamed tuple of its fields wherever one is wanted: names drop, and are never added ([Structural Coercion](#structural-coercion)). A struct is not compared with `==` ([2.1](#21-unified-value-model)).

#### Struct Constructors

A struct type's name called like a function makes one, with a value for every field: positionally in declaration order, or by name in any order. A field whose value is a variable of the field's name is written with a trailing colon, `(x:, y:)` for `(x: x, y: y)`. Every field gets a value: there are no defaults (`Point expects 2 fields, got 1: no value for y`). A value that does not fit its field is reported for that field: with `k: i64`, `Point(p.x * k, p.y * k)` for `(x: i32, y: i32)` is `field x: cannot assign i64 to i32`, and the same for `y`. A constructor call is a tuple literal of its type, and goes wherever one goes: behind `&` (`&Point(1, 2)`, a `*Point`), after `mut` (`mut Point(1, 2)` for a `*mut Point`, and `data spot = mut Point(1, 2)`, a `*mut Point`), and as the whole value of a `data` (`data origin = Point(1, 2)`, a `*Point`, [Literals in Memory](#literals-in-memory)).

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)
type Size = (w: f32, h: f32)
type Rect = (origin: Point, size: Size)

func area(r: Rect) -> f32 => r.size.w * r.size.h
func at(x: f32, y: f32) -> Point => (x:, y:)

test "constructors" {
  let p = Point(1.0, 2.0)                       // positional
  let q = Point(y: 4.0, x: 3.0)                 // by name, any order
  let r = Rect(p, (w: 10.0, h: 5.0))            // nested
  assert q.x == 3.0
  assert area(r) == 50.0
  assert at(5.0, 6.0).y == 6.0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

An argument with a name is for the field of that name, and one without is for the field at its place, so positional and named arguments mix:

```ents
type Point = (x: f32, y: f32)

func half(x: f32) -> Point => Point(x, y: x / 2.0)

test "arguments by place and by name" {
  assert half(4.0).y == 2.0
  assert Point(y: 1.0, x: 3.0).x == 3.0
}
```

Each field is given once:

```ents
type Point = (x: f32, y: f32)

func f(x: f32) -> f32 => Point(x, y: 2.0).y
func g() -> f32 => Point(2.0, x: 1.0).x
func h() -> f32 => Point(y: 1.0, 2.0).x
```

```errors
Point: field 'x' is given twice
Point: field 'y' is given twice
```

A tuple literal with names among its elements gives the fields the same way, wherever it meets a struct: as a variable's value (by `let`, `=` or a pattern), an argument, a receiver, a returned value, a field of a larger struct, an element of an array, the value of a global or of `data`, the literal `&` lays out, a value stored through a pointer, or the value of a branch of an `if` that is one of these. As a `Point`, `(y: 2.0, x: 1.0)` has an `x` of 1.0. A tuple literal without names gives the fields by position, whatever the struct calls them. Only a literal is taken by name: a value made elsewhere keeps its order, and one whose fields have the struct's names in another order is not that struct ([9.2](#structural-coercion)); it is given the struct's type where it is made. A slice is made from a tuple literal with the names `ptr` and `len`, in either order, as a struct is, so `(len: n, ptr: p)` is a slice too, though a slice is no struct ([2.1](#21-unified-value-model)):

```ents
type Point = (x: f32, y: f32)

func by_name() -> Point => (y: 2.0, x: 1.0)
func by_place() -> Point => (2.0, 1.0)
func first(p: [*]u8, n: u32) -> []u8 => (len: n, ptr: p)

test "a literal with names by name, one without by position" {
  assert by_name().x == 1.0
  assert by_place().x == 2.0
  assert first("abc", 2).len == 2
}
```

A name the struct has no field of is an error, and so is a field given twice or not at all, and a value more than the struct has fields (`Point expects 2 fields, got 3`, reported beside the unknown name in `(x: 1.0, y: 2.0, z: 3.0)`). A tuple type without names, such as `(f32, f32)`, has no field a name could give. The errors name the fields there are:

```ents
type Point = (x: f32, y: f32)

func a() -> Point => (x: 1.0, z: 2.0)
func b() -> Point => (x: 1.0)
func c() -> Point => (y: 1.0, 2.0)
func d() -> (f32, f32) => (x: 1.0, y: 2.0)
func e() -> Point {
  let v = (y: 1.0:f32, x: 2.0:f32)
  return v
}
func g() -> Point => (x: 1.0, y: 2.0, z: 3.0)
```

```errors
field 'z' not found in Point, whose fields are x and y
Point expects 2 fields, got 1: no value for y
Point: field 'y' is given twice
field 'x' not found in (f32, f32), whose fields have no names: give the values by position
field 'y' not found in (f32, f32), whose fields have no names: give the values by position
cannot assign (y: f32, x: f32) to Point: its fields have the names of Point's in another order, and only a literal gives fields by name; give the value the type Point where it is made
Point expects 2 fields, got 3
field 'z' not found in Point, whose fields are x and y
```

The values are computed in the order they are written, and then each goes to its field, for a constructor and a literal alike: `Point(y: f(), x: g())` calls `f` before `g`. Where the fields are written in the order the type declares them, that is all there is to it. Where they are not, a value that something written after it could change or tell apart (a call, a read of memory or of a global, anything that can trap) is computed in its turn and waits in a local until its field's place comes; a constant, a local that no other value sets, or arithmetic on them that cannot trap is computed at its field's place, as nothing can tell the difference:

```ents
type Point = (x: i32, y: i32)

global seen: i32 = 0

func tick(v: i32) -> i32 {
  seen = seen * 10 + v
  return v
}

test "values in the order written, fields by name" {
  let p = Point(y: tick(1), x: tick(2))
  assert seen == 12
  assert p.x == 2
  let q: Point = (y: tick(3), x: tick(4))
  assert seen == 1234
  assert q.y == 3
}
```

<!-- spec:end -->

#### Struct Field Access

A field is reached the same way wherever its struct is: in a variable, behind a pointer, in an array, or in the result of a call, and fields of fields chain. In a variable, each field is a register of its own, and assigning one changes that register. Through a pointer, `p.x` reads or writes memory ([9.6](#96-structs-and-slices-in-memory)), and a write needs a `*mut` pointer. A field of a call's result is read and the rest dropped.

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)
type Rect = (origin: Point, size: (w: f32, h: f32))

func bounds() -> Rect => Rect(Point(0.0, 0.0), (w: 100.0, h: 50.0))

func nudge(p: *mut Point, list: [*]mut Rect, i: u32) -> f32 {
  p.x = 0.0                    // a field of the Point that p points to
  p.y += 1.0
  list[i].origin.x = p.x       // a field of a field of an element
  let r = bounds()
  r.size.w = 2.0               // a field of a field of a variable
  return bounds().size.h       // a field of a call's result
}

data spot: *mut Point = mut (5.0, 5.0)
data rects: *mut [2]Rect = mut [((1.0, 1.0), (2.0, 2.0)), ((3.0, 3.0), (4.0, 4.0))]

test "fields wherever the struct is" {
  assert nudge(spot, rects, 1) == 50.0
  assert spot.y == 6.0
  assert rects[1].origin.x == 0.0
}
```

<!-- spec:end -->

#### Types That Refer to Themselves

A type can refer to itself through a pointer or a slice: what it holds there is an address, and the field is the type again at any depth. Two such types are one type when nothing on the way round tells them apart, as aliases always are.

<!-- spec:begin compile -->

```ents
type Node = (next: ?*Node, v: u32)
type Tree = (kids: []Tree, v: u32)

export func third(h: *Node) -> u32 {
  if let a = h.next {
    if let b = a.next { return b.v }
  }
  return 0
}

export func depth(t: Tree) -> u32 {
  let deepest: u32 = 0
  for k in t.kids {
    deepest = max(deepest, depth(k))
  }
  return deepest + 1
}
```

A type that holds itself as a value, in a field or an array, would have no size:

```ents
type Node = (next: Node, v: u32)
```

```errors
type 'Node' contains itself: a type can only refer to itself through a pointer or a slice
```

<!-- spec:end -->

A struct type can take type parameters: `func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)` declares a generic type, `Vec(u32)` is the struct it gives for `u32`, and `Vec(u32)(p, 0, cap)` constructs one like any constructor ([8.5](#85-generic-types)).

### 2.9 Enum Types (Algebraic Data Types)

An enum is a tagged union: a value of it is one of its variants, and each variant can carry a payload. `enum Name { Variant, Variant(fields), ... }` declares one at module level (in a test or a function body it is a syntax error, and `export enum` is one too: a type is not exported, [7.2](#72-exports)). The enum's name and each variant's start with a capital letter ([1.3](#13-type-identifiers)), and the commas between variants are optional. A variant without parentheses is a **unit variant**; a **payload variant** has a field list in parentheses, exactly a struct's ([2.8](#28-struct-types)): each field `name: Type`, or a type alone for a field by position, and never empty (`Rgb()` is a syntax error). A variant's **tag** is its place in the declaration, from 0.

<!-- spec:begin compile -->

```ents
enum Color {
  Red,
  Blue,
  Green,
  Rgb(r: u8, g: u8, b: u8),
  Hsl(h: u8, s: u8, l: u8),
  Grey(b: u8),
  Darker(c: *Color)
}

enum Json {
  Null,
  Boolean(bool),
  Number(f64),
  String([]u8),
  Array([]Json),
  Object([]([]u8, Json))
}

enum Dir { North East South West }

func tag(c: Color) -> u32 {
  if let Red = c { return 0 }
  elif let Blue = c { return 1 }
  elif let Green = c { return 2 }
  elif let Rgb = c { return 3 }
  elif let Hsl = c { return 4 }
  elif let Grey = c { return 5 }
  elif let Darker = c { return 6 }
}

test "a variant's tag is its place" {
  assert tag(Red) == 0 && tag(Green) == 2 && tag(Grey(9)) == 5
}
```

<!-- spec:end -->

An enum holds itself only through a pointer or a slice, as a struct does ([Types That Refer to Themselves](#types-that-refer-to-themselves)): `Array([]Json)` and `Darker(c: *Color)` are fine, and `Cons(i32, List)` is `type 'List' contains itself: a type can only refer to itself through a pointer or a slice`.

#### Values

A unit variant is its name, written as a value: `Red`. A payload variant is built as a struct is ([Struct Constructors](#struct-constructors)), with the same rules and messages: a value for every field, by position in declaration order or by name in any order, mixed, `name:` for `name: name`; the values are computed in the order written, each then going to its field. A value's type is its enum: nothing about where it is used chooses the variant or the enum.

<!-- spec:begin compile -->

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }

func paint(level: u8, r: u8) -> [3]Color => [Red, Grey(level), Rgb(r, b: 0, g: 0)]

func green(c: Color) -> u8 => if let Rgb(g:) = c { g } else { 0 }

test "values and constructors" {
  let cs = paint(7, 200)
  let g: u8 = 9
  assert green(cs[2]) == 0 && green(Rgb(1, g:, b: 3)) == 9
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }
enum Color2 { Rgb2(r: u8, g: u8, b: u8), Grey2(u8) }

func a() -> Color => Red()
func b() -> Color => Rgb
func c() -> Color => Rgb(1)
func d() -> Color => Rgb(1, 2, x: 3)
func e(x: i32) -> Color => Rgb(x, 2, 3)
func f() -> Color2 => Grey2(level: 3)
func g() -> Color => Color
func h() -> u32 => Purple(1)
```

```errors
Red is a unit variant: write Red, without parentheses
Rgb carries a payload: write Rgb(r, g, b)
Rgb expects 3 fields, got 1: no value for g and b
field 'x' not found in Rgb, whose fields are r, g and b
field r: cannot assign i32 to u8
field 'level' not found in Grey2, whose fields have no names: give the values by position
'Color' is an enum: a value of it is one of its variants (Red, Rgb or Grey)
unknown identifier 'Purple'
```

<!-- spec:end -->

A value is read only by `if let` and `elif let` ([6.3](#63-if-let-bindings)): an enum has no members (`c.r` is `no field 'r' on type Color: take a variant apart with if let`), and `let (a, b) = c` is `cannot destructure non-tuple type: Color`. Assigning a variable of an enum sets all of it.

#### How variants are named

A variant's name is a name of its module, in the one namespace of the module's capitalised names: its types, its enums, their variants, and its generic types, declared or imported. **Each of these names is declared once in its module.** The declarations are taken in source order, an enum's name before its variants, and one whose name an earlier one has is refused where its name is written, `'Red' is already declared (first declared at 1:14)`, before anything else of the module is checked. The first declaration stands everywhere: a `type`, enum or generic type declared second is left out (nothing in it is checked). An enum left out declares no variants either, so their names are free for the module's other declarations, and a use of one that names nothing else is a refused value, as is a pattern on the enum that stands naming a variant of the one left out: the clash is their one error. An enum one of whose variants is declared second keeps that variant in its type, so a pattern on a value of it still finds it, while the bare name is the first declaration's. So two enums of one module cannot both have a variant `Red`, and a variant cannot have the name of a type, of an enum (its own too) or of a generic type. A variant never meets a function, a global, a `def` or `data`, whose names start with a lower-case letter, and a type parameter cannot take a variant's name (`type parameter 'Red' has the name of a variant declared in this module`).

<!-- spec:begin compile -->

```ents
enum Light { Red, Amber, Green }
enum Color { Red, Blue }
type Amber = u32
type P = (x: i32, y: i32)
type P = (a: u8)
func Vec(comptime T: type) -> type => (p: *T)
type Vec = u32
enum Json { Json }

func x(p: P) -> i32 => p.x
```

```errors
'Red' is already declared (first declared at 1:14)
'Amber' is already declared (first declared at 1:19)
'P' is already declared (first declared at 4:6)
'Vec' is already declared (first declared at 6:6)
'Json' is already declared (first declared at 8:6)
```

```ents
enum Q { A }
enum Q { B, C }
enum R { B }

func f() -> R => B
func g() -> u32 { let x = C
  return 0 }
func h(q: Q) -> u32 => if let A = q { 1 } elif let C = q { 2 } else { 0 }
```

```errors
'Q' is already declared (first declared at 1:6)
```

<!-- spec:end -->

In an expression a capitalised name is the module's: a variant, or a type (a struct's constructor). In a pattern the name is looked up among the variants of the value's enum, not in the module ([Variant Patterns](#variant-patterns)). An enum takes the names of all its variants: a module cannot declare two enums that share a variant name, nor an enum whose variant is named as one of its types. Another module's enum is imported by its name, and each variant that the module builds a value of by its own ([7.1](#types-of-another-file)); a pattern needs no import, since it finds its names in the value's enum. So with `export enum Token { None, Word([]u8) }` in one library and `export enum Json { None, Number(f64) }` in another, a module can use both types and take the values of both apart, and it can import the `None` of one of them. A qualified form, `Color.Red`, is a syntax error today and free for a later design that lets variants of two enums share a name.

#### Identity

An enum type is structural, as a struct is ([2.8](#28-struct-types)): two enum types are one type when they have the same variants, with the same names, in the same order, and the same payloads (field names and types). The name is for messages. So `type Hue = Color` is another name for `Color`, and a module that restates another's enum with the same variants has the same type; with the variants in another order, or a field of another type, it is another type (`argument 1: cannot assign Shape to Shape`, said with both written out where they read alike). An enum converts to no other type, and there is no coercion between enums whose payloads would be held alike. In messages and hovers an enum is its name; written out it is `enum { Red, Rgb(r: u8, g: u8, b: u8) }`.

<!-- spec:begin compile -->

```ents
enum Shape { Dot, Circle(r: f32) }
type Form = Shape

func area(s: Form) -> f32 => if let Dot = s { 0.0 } elif let Circle(r) = s { 3.0 * r * r }

test "a name for an enum is the enum" {
  assert area(Circle(2.0)) == 12.0
}
```

<!-- spec:end -->

#### Where an enum is allowed

An enum goes wherever a value type goes: a parameter, a result, a `let`, a `global` (exported or imported too), a field of a struct or tuple, an element of a fixed array, what a pointer, a many-pointer, a slice or a `*[N]T` points to, `data`, a payload field of another enum, a type argument of a generic function or type ([8](#8-generics)). Not allowed:

| Not allowed | Error |
|---|---|
| `?Color` | `cannot make Color optional: only a pointer or a slice has a none` |
| `def c = Red` | `def value must be a number or a bool: Red is a value of the enum Color; use a global` |
| a terminated array of enums, `*[!]Color`, or of structs that hold one | `*[!]Color: the elements of a terminated array are integers or pointers, which end it where they are zero` |
| a variant's name as a type, `c: Red` | `'Red' is a variant of Color, not a type: write Color` |
| an enum with no variants, `enum Never {}` | `enum 'Never' has no variants` |
| a payload field name twice, `Rgb(r: u8, r: u8)` | `Rgb: field 'r' is declared twice` |
| a function type in a payload (**Not implemented**) | `an enum payload cannot hold a function yet: (u32) -> u32, in Fn` |

A terminated array ends at its first element that is zero, and its elements are integers or pointers ([2.5](#25-pointer-types)): a sequence of enums is a slice, `[]Color`, as any array in memory holds them.

<!-- spec:begin compile -->

```ents
enum Color { Red, Grey(b: u8) }
type Cell = (e: E, n: u16)
enum E { A, B(u8) }
enum Never {}
enum Twice { Rgb(r: u8, r: u8) }
enum Call { Fn((u32) -> u32) }
def c = Red

func f(x: Red) -> u32 => 1
func g(x: ?Color) -> u32 => 1
func h(p: *[!]Color, q: *[!]Cell) -> u32 => 1
data list: []E = [A, B(1)]
```

```errors
enum 'Never' has no variants
Rgb: field 'r' is declared twice
an enum payload cannot hold a function yet: (u32) -> u32, in Fn
def value must be a number or a bool: Red is a value of the enum Color; use a global
'Red' is a variant of Color, not a type: write Color
cannot make Color optional: only a pointer or a slice has a none
*[!]Color: the elements of a terminated array are integers or pointers, which end it where they are zero
*[!]Cell: the elements of a terminated array are integers or pointers, which end it where they are zero
```

<!-- spec:end -->

#### Zero

The zero of an enum is its first variant, every part of its payload zero: in registers tag 0 and every slot 0. Bytes that are all zero load as the zero: `data` the value does not set, a fill of bytes with 0 (`(p as *mut [8]u8)[..] = 0`). Storing the zero is not zeroing the bytes: it writes tag 0 and the first variant's fields, and the other bytes keep what they held. A program that wants no default variant puts a unit variant first (`enum Slot { Empty, Full(u32) }`).

<!-- spec:begin compile -->

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }

data cell = mut [Rgb(1, 2, 3)]     // a *mut [1]Color
data cells = mut [Red; 8]          // forty zero bytes

test "storing the zero leaves the other bytes" {
  cell[0] = Red
  let bytes = cell.u8
  assert bytes[0] == 0 && bytes[1] == 1 && bytes[2] == 2 && bytes[3] == 3
  assert if let Red = cell[0] { true } else { false }
}

test "zeroed memory holds the first variant" {
  assert if let Red = cells[7] { true } else { false }
}
```

<!-- spec:end -->

#### Operators, casts and sizeof

`==` and `!=` compare two values of one enum **whose every variant is a unit variant**, by their tags. On an enum with a payload variant, `==` is `'==' cannot be applied to Color and Color: an enum with a payload is compared with if let`. No other operator takes an enum, and no builtin does: an enum of unit variants is one `i32` in wasm, and no integer to the checker. Refused as for a struct: arithmetic, bitwise and shift operators (`'+' cannot be applied to Dir and int(1)`), `<` and the other orderings (`'<' cannot be applied to Dir and Dir`), unary operators (`'-' needs a number, not Dir`), compound assignment, builtins (`min requires a numeric type, got Dir`), an index, a loop count (`cannot iterate over Dir: ...`), and a condition (`condition must be bool, not Dir`). A refused arithmetic, bitwise or shift operator, unary `-` or `~`, or builtin is a refused value, on an enum as on any other type: where its result is used, as `d & 1` returned for a `u32`, nothing more is said. A comparison or a logical operator (`<`, `==`, `!`, `&&`) is a `bool` whatever it is given, so what it is used for is checked as a `bool` is: `d < e` returned for a `u32` is also `cannot assign bool to u32`.

No cast takes or gives an enum value, but a cast to its own type: `c as u32` is `cannot cast Color to u32: an enum is no number; take it apart with if let`, and `3 as Dir` is `cannot cast i32 to Dir: an enum value is made by naming its variant`. A pointer to an enum casts as any pointer does ([Explicit Casts](#explicit-casts)): `p as *u8` reads its tag's byte. Such a cast, a range copy of bytes and a host that writes memory are the ways a tag no variant has gets into memory.

`sizeof(E)` is the tag's bytes plus the largest payload's bytes ([Memory Representation](#memory-representation)): 1 for `Dir`, 5 for `Color`, 9 for `Json`. It is also the stride of `[*]E`, `*[N]E` and `[]E`.

<!-- spec:begin compile -->

```ents
enum Dir { North, East, South, West }
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }
enum Json { Null, Boolean(bool), Number(f64), String([]u8), Array([]Json), Object([]([]u8, Json)) }

data spot = mut [Grey(7)]

func is_north(d: Dir) -> bool => d == North
func tag_of(p: *Color) -> u8 => (p as *u8).*

test "equality, pointer casts and sizes" {
  assert is_north(North) && !is_north(West) && East != South
  assert tag_of(&spot[0]) == 5
  assert sizeof(Dir) == 1 && sizeof(Color) == 5 && sizeof(Json) == 9
}
```

```ents
enum Dir { North, East, South, West }
enum Color { Red, Grey(b: u8) }

func a(x: Color, y: Color) -> bool => x == y
func b(d: Dir) -> u32 { let x = d + 1
  return 0 }
func c(d: Dir, e: Dir) -> bool => d < e
func e(d: Dir) -> bool => !d
func f(d: Dir) { for i in d { } }
func g(d: Dir) -> i32 => if d { 1 } else { 0 }
func h(c: Color) -> u32 => c as u32
func i() -> Dir => 3 as Dir
func j(d: Dir) -> u32 => d & 1
func k(d: Dir) -> u32 => -d
func l(d: Dir) -> Dir => min(d, East)
```

```errors
'==' cannot be applied to Color and Color: an enum with a payload is compared with if let
'+' cannot be applied to Dir and int(1)
'<' cannot be applied to Dir and Dir
operand of '!' must be bool, not Dir
cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array
condition must be bool, not Dir
cannot cast Color to u32: an enum is no number; take it apart with if let
cannot cast i32 to Dir: an enum value is made by naming its variant
'&' cannot be applied to Dir and int(1)
'-' needs a number, not Dir
min requires a numeric type, got Dir
```

```ents
enum Dir { North, East, South, West }

func a(d: Dir) -> u32 => d & 1
func b(d: Dir, e: Dir) -> u32 => d < e
```

```errors
'&' cannot be applied to Dir and int(1)
'<' cannot be applied to Dir and Dir
cannot assign bool to u32
```

<!-- spec:end -->

In the limits of [2.12](#212-limits) an enum counts 1, each variant 1, and each payload field what its type counts: `Dir` is 5 parts and `Color` 17. So an enum has at most 65535 unit variants, and its tag in memory is a `u8` or a `u16`. Held by value, an enum is 1 + its slots registers ([Stack Representation](#stack-representation)), counted toward the registers of a function as a struct's fields are; a variant written into memory, `p.* = Small(0)`, counts only its fields' values, as it is stored as the struct of its tag and fields. An `if let` on an enum in memory loads it whole first, so it counts whole. Where an enum's value goes over the limit, the error says to keep its large payload behind a pointer, since the enum is held whole wherever its value is used: `Big(bytes: *[60000]u8)`, not `Big(bytes: [60000]u8)`.

`D13` below is 32767 parts (a struct is 1 and its fields what they count, `D0` 3), so `H` is 1 + 1 + 2 × 32767 = 65536 parts, the limit, and `I`, one variant more, is over it.

<!-- spec:begin compile -->

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum H { A(D13, D13) }
```

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum I { A(D13, D13), B }
```

```errors
type 'I' is too large: written out in full it has more than 65536 parts
```

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }

func copy(p: *mut Blob, q: *Blob) { p.* = q.* }              // its bytes, in no registers
func small(p: *Blob) -> bool => if let Small(_) = p.* { true } else { false }
```

```errors
function 'small' needs more than 50000 registers, the most a wasm function has (here Blob is 60001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

<!-- spec:end -->

#### Enum Representations

An enum has two representations: in **registers** (a parameter, a result, a variable, a global, a field or element of one held by value, the value of an expression) and in **memory**. Both are computed from the declaration alone.

##### Stack Representation

An enum held by value is **an `i32` tag, then its slots**:

1. Each variant's payload is laid out as the struct of its fields would be ([9.3](#93-wasm-type-mapping)): a number, bool or pointer one wasm value, a slice two (`ptr`, then `len`), a `u128` two `i64`s, a struct or tuple its fields in turn, a fixed array its elements in turn, a nested enum its own tag and slots. A unit variant's list is empty. The `j`-th value of a variant's list is its value at position `j`.
2. The enum has as many slots as the longest list.
3. Slot `j` holds, for each variant whose list reaches it, that variant's value at position `j`. Its wasm type is the one type those values have, where they have one; otherwise `i64` where one of them is an `i64` or an `f64`; otherwise `i32` (they are `i32`s and `f32`s).

So an enum of unit variants is its tag alone. Positions are strict: a value is never moved to an earlier slot another variant leaves free.

| Enum | Lists by variant | Registers |
|---|---|---|
| `Dir` | all empty | `i32` |
| `Color` | Rgb, Hsl `[i32 i32 i32]`; Grey `[i32]`; Darker `[i32]` | `i32 i32 i32 i32` |
| `Json` | Boolean `[i32]`; Number `[f64]`; String, Array, Object `[i32 i32]` | `i32 i64 i32` |
| `enum Shape { Dot(Point), Circle(at: Point, r: f32), Path([]Point) }`, `Point = (x: f32, y: f32)` | `[f32 f32]`, `[f32 f32 f32]`, `[i32 i32]` | `i32 i32 i32 f32` |
| `enum Num { Int(i64), Float(f64), Small(f32), Pair(u8, f32) }` | `[i64]`, `[f64]`, `[f32]`, `[i32 f32]` | `i32 i64 f32` |
| `enum Big { Small(u32), Large(u128) }` | `[i32]`, `[i64 i64]` | `i32 i64 i64` |

A value goes into its slot, and comes back out, bit for bit:

| Value → slot | In | Out |
|---|---|---|
| `i32` → `i64` | `i64.extend_i32_u` | `i32.wrap_i64` |
| `f64` → `i64` | `i64.reinterpret_f64` | `f64.reinterpret_i64` |
| `f32` → `i32` | `i32.reinterpret_f32` | `f32.reinterpret_i32` |
| `f32` → `i64` | `i32.reinterpret_f32`, then `i64.extend_i32_u` | `i32.wrap_i64`, then `f32.reinterpret_i32` |

A mix of `f32` and `f64` is an `i64`, not an `f64`: `f64.promote_f32` may change a NaN's bits, and a payload comes back as it went in. A slot a variant's list does not reach holds 0 in every value the compiler makes.

The registers are named after the variable: `c_tag`, then `c_0`, `c_1`, ...; an enum of unit variants alone is named as the variable is. Within a struct they nest as fields' names do (`px_c_tag`). A function with an enum parameter or result is the function with those wasm parameters and results, at the host boundary too ([7.2](#what-the-host-sees)), and an enum global is one wasm global per register, exported as `g_tag`, `g_0`, ... A global's initializer is a constant: a unit variant, or a constructor of constants; each register's constant is exactly the bits its value has at run time, so `A(-1)` of `enum M { A(i32), B(f64) }` is `4294967295` in its `i64` slot, the `i32`'s bits zero-extended. A payload value the compiler works out (`Grey(3 + 4)`, `A(k * -1000)`, `W(1:u128 << 100)`) is folded the same way, to the bits of the value it has: the initializer holds no instruction but constants.

A variant is built as its tag constant, then its payload's values in the order written, each put in its slot, then a 0 for each slot its list does not reach. A value written as separate parts (a variable's read, a tuple or a constructor) is put part by part, each with its conversion; one computed whole (a call, an `if`, a load) stays as it is where no value of it is converted, and else goes through scratch locals. That is all a variant costs: `grey` below is the same module as the registers written out, and so is `g`.

<!-- spec:begin compile -->

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }

export func grey(level: u8) -> Color => Grey(level)
```

```ents same-wasm
export func grey(level: u8) -> (u32, u32, u32, u32) => (5, level, 0, 0)
```

```ents
enum M { A(i32), B(f64) }
export global g: M = A(-1)
```

```ents same-wasm
export global g_tag: u32 = 0
export global g_0: u64 = 4294967295
```

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }
enum M { A(i32), B(f64) }
enum L { S(u32), W(u128) }
def k = 7
export global c: Color = Grey(3 + 4)
export global g: M = A(k * -1000)
export global h: M = B(1.5 * 2.0)
export global w: L = W(1:u128 << 100)
```

```ents same-wasm
export global c_tag: u32 = 5
export global c_0: u32 = 7
export global c_1: u32 = 0
export global c_2: u32 = 0
export global g_tag: u32 = 0
export global g_0: u64 = 4294960296
export global h_tag: u32 = 1
export global h_0: u64 = 0x4008000000000000
export global w_tag: u32 = 1
export global w_0: u64 = 0
export global w_1: u64 = 68719476736
```

```ents
enum Nan { F(f32), D(f64) }

func through(n: Nan) -> Nan => n
data bits = mut [0:u32]

test "a slot gives back the bits that went in" {
  bits[0] = 0x7fa00001                   // a NaN with a payload
  let x = bits.f32[0]
  let back = if let F(y) = through(F(x)) { y } else { 0.0 }
  bits.f32[0] = back
  assert bits[0] == 0x7fa00001
}
```

<!-- spec:end -->

##### Memory Representation

In memory an enum is byte-packed, with no padding but its own, as a struct is ([9.6](#96-structs-and-slices-in-memory)):

1. **The tag**, the smallest unsigned integer that counts the variants: `u8` for up to 256 variants, `u16` for up to 65536, else `u32` (which the limit of 65535 variants keeps from arising).
2. **The payload** of the variant the tag names, right after it, its fields packed as a struct's are.
3. **Padding** up to the largest payload: the size is the tag's bytes plus the largest payload's bytes, whichever variant it holds.

The tag's width changes at 257 variants: `Byte` below has 256 and a `u8` tag, `Wide` has 257 and a `u16` tag, stored little-endian as every integer is.

<!-- spec:begin compile -->

```ents
enum Byte { A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15, A16, A17, A18, A19, A20, A21, A22, A23, A24, A25, A26, A27, A28, A29, A30, A31, A32, A33, A34, A35, A36, A37, A38, A39, A40, A41, A42, A43, A44, A45, A46, A47, A48, A49, A50, A51, A52, A53, A54, A55, A56, A57, A58, A59, A60, A61, A62, A63, A64, A65, A66, A67, A68, A69, A70, A71, A72, A73, A74, A75, A76, A77, A78, A79, A80, A81, A82, A83, A84, A85, A86, A87, A88, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109, A110, A111, A112, A113, A114, A115, A116, A117, A118, A119, A120, A121, A122, A123, A124, A125, A126, A127, A128, A129, A130, A131, A132, A133, A134, A135, A136, A137, A138, A139, A140, A141, A142, A143, A144, A145, A146, A147, A148, A149, A150, A151, A152, A153, A154, A155, A156, A157, A158, A159, A160, A161, A162, A163, A164, A165, A166, A167, A168, A169, A170, A171, A172, A173, A174, A175, A176, A177, A178, A179, A180, A181, A182, A183, A184, A185, A186, A187, A188, A189, A190, A191, A192, A193, A194, A195, A196, A197, A198, A199, A200, A201, A202, A203, A204, A205, A206, A207, A208, A209, A210, A211, A212, A213, A214, A215, A216, A217, A218, A219, A220, A221, A222, A223, A224, A225, A226, A227, A228, A229, A230, A231, A232, A233, A234, A235, A236, A237, A238, A239, A240, A241, A242, A243, A244, A245, A246, A247, A248, A249, A250, A251, A252, A253, A254, A255 }
enum Wide { B0, B1, B2, B3, B4, B5, B6, B7, B8, B9, B10, B11, B12, B13, B14, B15, B16, B17, B18, B19, B20, B21, B22, B23, B24, B25, B26, B27, B28, B29, B30, B31, B32, B33, B34, B35, B36, B37, B38, B39, B40, B41, B42, B43, B44, B45, B46, B47, B48, B49, B50, B51, B52, B53, B54, B55, B56, B57, B58, B59, B60, B61, B62, B63, B64, B65, B66, B67, B68, B69, B70, B71, B72, B73, B74, B75, B76, B77, B78, B79, B80, B81, B82, B83, B84, B85, B86, B87, B88, B89, B90, B91, B92, B93, B94, B95, B96, B97, B98, B99, B100, B101, B102, B103, B104, B105, B106, B107, B108, B109, B110, B111, B112, B113, B114, B115, B116, B117, B118, B119, B120, B121, B122, B123, B124, B125, B126, B127, B128, B129, B130, B131, B132, B133, B134, B135, B136, B137, B138, B139, B140, B141, B142, B143, B144, B145, B146, B147, B148, B149, B150, B151, B152, B153, B154, B155, B156, B157, B158, B159, B160, B161, B162, B163, B164, B165, B166, B167, B168, B169, B170, B171, B172, B173, B174, B175, B176, B177, B178, B179, B180, B181, B182, B183, B184, B185, B186, B187, B188, B189, B190, B191, B192, B193, B194, B195, B196, B197, B198, B199, B200, B201, B202, B203, B204, B205, B206, B207, B208, B209, B210, B211, B212, B213, B214, B215, B216, B217, B218, B219, B220, B221, B222, B223, B224, B225, B226, B227, B228, B229, B230, B231, B232, B233, B234, B235, B236, B237, B238, B239, B240, B241, B242, B243, B244, B245, B246, B247, B248, B249, B250, B251, B252, B253, B254, B255, B256 }

data bytes = mut [A255, A0]
data wides = mut [B256, B1]

func is_last(p: *Wide) -> bool => if let B256 = p.* { true } else { false }

test "a tag is a u8 up to 256 variants, then a u16" {
  assert sizeof(Byte) == 1 && sizeof(Wide) == 2
  let b = bytes.u8
  assert b[0] == 255 && b[1] == 0
  let w = wides.u8
  assert w[0] == 0 && w[1] == 1 && w[2] == 1 && w[3] == 0
  assert is_last(&wides[0]) && !is_last(&wides[1])
}
```

<!-- spec:end -->

```
Color (5 bytes)                 Json (9 bytes)
Red:    [0][__][__][__][__]     Null:    [0][__ __ __ __ __ __ __ __]
Blue:   [1][__][__][__][__]     Boolean: [1][b][__ __ __ __ __ __ __]
Green:  [2][__][__][__][__]     Number:  [2][f64 f64 f64 f64 f64 f64 f64 f64]
Rgb:    [3][r][g][b][__]        String:  [3][ptr ptr ptr ptr][len len len len]
Hsl:    [4][h][s][l][__]        Array:   [4][ptr ptr ptr ptr][len len len len]
Grey:   [5][b][__][__][__]      Object:  [5][ptr ptr ptr ptr][len len len len]
Darker: [6][ptr ptr ptr ptr]
```

**Loads.** An enum is loaded by reading its tag, then the fields of the variant the tag names into their slots, the other slots 0: the tag's load, then one `if` for each payload variant, each in the `else` of the one before (with more than 64 payload variants, or where they would nest too deep, these are flat, [11.3](#113-control-flow-instructions)). The address is evaluated once. A tag no variant has is not checked by a load; an `if let` chain that names every variant traps on it, but for an enum of two variants, whose tag is a bool, and to which it is the second variant ([Variant Patterns](#variant-patterns)). Every read of an enum in memory as a value is this load, but for a copy to another place in memory, below: `let c = p.*`, `for c in xs`, an argument, an `if let` on a place in memory.

**Stores.** A variant written there (`p.* = Grey(k)`) is stored as the struct of its tag and its fields; any other value (a variable, a call, a load) is computed whole, then its tag is stored, then one `if` for each payload variant stores that variant's fields from its slots (flat for more than 64, or where they would nest too deep, [11.3](#113-control-flow-instructions)). The padding is left as it was. A copy from one place in memory to another (`p.* = q.*`) moves all the bytes of the enum, as it does those of any value, whatever its tag ([11.4](#114-memory-access)), and a range filled with a variant whose tag and fields are zeros is one `memory.fill` ([Filling and Copying](#filling-and-copying)): both write the padding too, so keep nothing there. A tag is stored in its width: a tag no variant has that comes from a host is stored truncated to its low 8 or 16 bits, and where those are a variant's tag the place then holds that variant, with whatever bytes its fields held before ([What the host sees](#what-the-host-sees)).

A struct, tuple or fixed array that holds an enum is loaded and stored part by part, in field order, its enum parts as above. A literal laid out in memory lays a variant out as its tag, its fields and zeros for the padding; a part only known when it runs is stored each time it runs. A variant is no literal by itself: one enum in `data` is written with its type, `data spot: *Color = Red`, or, to be written to, as the one-element array `data spot = mut [Red]`.

<!-- spec:begin compile -->

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }
enum Json { Null, Boolean(bool), Number(f64), String([]u8), Array([]Json), Object([]([]u8, Json)) }
type Pixel = (c: Color, a: u8)

data palette: *[3]Color = [Red, Rgb(10, 20, 30), Grey(7)]
data doc: *[2]Json = [String("hi"), Number(1.5)]
data room = mut [0:u8; 32]

func bytes(p: *Color) -> *[5]u8 => p.u8
func level(p: *Pixel) -> u8 => if let Grey(b) = p.c { b } else { 0 }

test "the bytes of variants in data" {
  let b = palette.u8
  assert b[0] == 0 && b[5] == 3 && b[6] == 10 && b[8] == 30 && b[9] == 0 && b[10] == 5 && b[11] == 7
  let d = doc.u8
  assert d[0] == 3 && d[5] == 2 && d[9] == 2
  assert if let String(s) = doc[0] { s.len == 2 && s[1] == 'i' } else { false }
}

test "a struct that holds an enum is stored part by part" {
  room[..] = 0xff
  let cells = room as *mut [4]Color
  cells[0..1] = Red
  assert room[0] == 0 && room[5] == 0xff
  let px = room as *mut Pixel
  px.* = Pixel(Grey(9), 4)
  assert room[0] == 5 && room[1] == 9 && room[5] == 4
  assert level(px) == 9
}
```

```ents
enum Color { Red, Grey(b: u8) }
data spot = Red

func f() -> u32 {
  let p = &Grey(7)
  return 0
}
```

```errors
data value must be a literal (array, string, tuple, or scalar)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

<!-- spec:end -->

### 2.10 Type Conversions

**An integer never becomes a float implicitly, and a float never becomes an integer implicitly.** Even an `i32` that fits exactly in an `f64` changes kind. Write `n to f64` to convert its value. This applies wherever operands meet and wherever a value is given a type, including at a builtin. A sum, product or comparison that mixes them names each integer operand at once (`a + b + c` with `a: f64` names `b` and `c`), and what the refused value is used for (`floor(x * n)`) says nothing more.

<!-- spec:begin compile -->

```ents
func scale(x: i32, y: f64) -> f64 => x to f64 * y
func real(n: i32) -> f64 { return n to f64 }

test "a cast changes the kind of number" {
  assert scale(5, 0.5) == 2.5
  assert real(-3) == -3.0
  assert real(3) to i32 == 3
}
```

```ents
func scale(x: i32, y: f64) -> f64 => x * y
func real(n: i32) -> f64 { return n }
func fifth(x: i32) -> f64 => x * 0.2
func total(a: f64, b: i32, c: i32) -> f64 => a + b + c
func roll(x: f64, n: i32) -> i32 => floor(x * n) to i32
```

```errors
an integer never becomes a float implicitly: write x to f64
an integer never becomes a float implicitly: write n to f64
float literal 0.2 meets i32: write x to f64
an integer never becomes a float implicitly: write b to f64
an integer never becomes a float implicitly: write c to f64
an integer never becomes a float implicitly: write n to f64
```

<!-- spec:end -->

A value changes type in three ways:

- **Implicitly**, where nothing is lost: a number widens within its kind to a type that holds all its values, a ranged integer converts to any integer type that holds its whole range, a mutable pointer is used as a const one, a pointer to an array is used as a slice, and the others listed in [Every Implicit Conversion](#every-implicit-conversion).
- **By taking the type it meets.** Every value of a literal type must fit the concrete type it meets ([3.3](#33-variables)).
- **By an explicit conversion**, with the keyword that says what the machine does ([Explicit Casts](#explicit-casts)).

Nothing else converts. Every other mismatch is a compile error.

#### Implicit Widening

A number widens implicitly to a type of the same kind that holds every value of its own.

```
i8 → i16 → i32 → i64
u8 → u16 → u32 → u64 → u128 → u256 → u512
f32 → f64
```

An unsigned integer also widens to a wider signed one, which holds all its values: `u8` → `i16`, `u32` → `i64`. A signed integer never widens to an unsigned one (an `i8` is no `u64`), the wide ones among them (a signed integer becomes a `u128` by a cast, `x as u128`, [2.2](#22-primitive-types)), and two types of one width but other signedness, `i32` and `u32`, are neither of them the other.

A ranged integer ([Ranged Integers](#ranged-integers)) widens as the type it ranges over does, and to a wider range of its own type: a `u32#8` is a `u32#16`, a `u32` or an `i64`.

**A ranged integer converts to any integer type that holds its whole range**, narrower or signed: a `uN#K` holds 0 through K - 1, and goes where every one of those values is a value, as a widening does. A `u32#256` is a `u8` and an `i16`, a `u32#128` an `i8`, a `u64#16` a `u8#16`; a `u32#257` is no `u8`, a `u32#256` no `i8`. The range is the one the compiler proved ([Ranged Integers](#ranged-integers)), so `let c: u8 = (256 - (sum % 256)) % 256` takes a `u16` sum's checksum with no cast, and `let c: u8 = 1 + sum % 256`, a `u16#257`, is refused. A float takes no part: a `u64#256` is no `f32`, as a `u64` is none. The value is the same number, so the instruction is at most a wrap: nothing from a `u32#256` to a `u8`, both an `i32`, and `i32.wrap_i64` from a `u64#256`, with no mask, since the value already fits ([11.1](#111-widening-instructions-implicit)). In memory the bits differ, so a `[]u32#4` is no `[]u8`.

These conversions apply when operands agree and when a value reaches a destination ([3.3](#33-variables)). Two concrete numbers agree if one widens to the other; a range never makes the agreed type narrower, since operands agree on the type the operator computes in ([3.3](#33-variables)), and values that join keep the larger of their bounds in it ([Ranged Integers](#ranged-integers)). A `u8` and a `u32` agree on `u32`. Neither a `u8` nor an `i8` widens to the other. To add them as `i16`s, write `a as i16 + b`. The same rule applies in comparisons, branches, array literals, `min`, `max` and generic calls.

A destination can widen a value at a declaration, assignment, call, field, return or expression body. In `x += n`, `n` must fit or widen to the type of `x`. A tuple literal supplies its fields independently. The elements of an array literal first [agree](#33-variables) on one type, even when the array has a written destination. Only then can each element go to the destination’s element type, which takes every value below the bound they agree on: with `w: u64#9` and `j: u32`, `[w, j]` agrees on `u64#4294967296` and fits a `[2]u32`. A struct, tuple or array already held as a value keeps its layout.

<!-- spec:begin compile -->

```ents
type Sample = (count: i64, mean: f64)

func scale(r: f64, n: f32) -> f64 => r * n        // n widens to f64

func total(a: u8, b: i32, c: i64) -> i64 {
  let sum: i64 = a                                 // u8 to i64
  sum += b                                         // i32 to i64
  return sum + c
}

func sample(n: i32, mean: f32) -> Sample => Sample(n, mean)

func pick(c: bool, n: f32, x: f64) -> f64 {
  let v = if c { n } else { x }                    // an f64: n widens
  return v
}

func either(c: bool, a: u8, b: i8) -> i16 => if c { a as i16 } else { b }   // both to the i16

test "a narrower value widens where it meets a wider type" {
  assert scale(1.5, 4.0) == 6.0
  assert total(200, -300, 5000000000) == 4999999900
  assert sample(3, 0.5).mean == 0.5
  assert pick(true, -2.0, 0.5) == -2.0
  assert either(true, 200, -5) == 200
  assert either(false, 200, -5) == -5
}
```

<!-- spec:end -->

The conversion is an instruction only when the WebAssembly type changes ([11.1](#111-widening-instructions-implicit)): `u8` → `i64` is `i64.extend_i32_u`, `f32` → `f64` is `f64.promote_f32`, and `u8` → `u32` is nothing, since every integer of 32 bits or fewer is a wasm `i32`. A constant with its type that is widened, where it meets a wider type, by a type written after it or by `to`, is one constant of the wider type: `(0.1:f32):f64` and `(0.1:f32) to f64` are both `(f64.const 0.10000000149011612)`, `(5:i32):i64` is `(i64.const 5)`, and `(1.0 + 1.0):f32` returned as an `f64` is `(f64.const 2)`. Arithmetic on floats that have their type is left to run, so `((0.1:f32) + (0.2:f32)):f32` met by an `f64` adds in `f32` and is then widened. An operator works in the type its own operands meet at, whatever type its result is then given: a value is widened before an operation only by the other operand. With `a: u8`, `a + 1` is a `u8` sum that wraps at 256, and `a + n` with `n: u32` adds in 32 bits. `let z: u16 = a * 3`, or a `-> u16` body `a * 3`, is a `u8` product widened afterwards: 44 for an `a` of 100. For a `u16` product, widen an operand first, `a:u16 * 3`. Directly after `(` a name and `:` name a field instead ([1.5](#15-literals)), so a sum in parentheses is widened as `((a):u16 + b) / 2` or `(a as u16 + b) / 2`:

<!-- spec:begin compile -->

```ents
func triple(a: u8) -> u16 => a * 3             // a u8 product, then widened
func triple16(a: u8) -> u16 => a:u16 * 3       // a u16 product
func mean(a: u8, b: u8) -> u16 => (a as u16 + b) / 2

test "an operator works in its operands' type" {
  assert triple(100) == 44                     // 300 wraps to 44 as a u8
  assert triple16(100) == 300
  assert mean(200, 100) == 150
}
```

```warnings
a * 3 is computed as u8 and can wrap before it widens to u16: write (a as u16) * 3, or (a * 3) as u8 if the wrap is meant
```

<!-- spec:end -->

**The compiler warns where arithmetic is widened too late**: where `+`, `-`, `*`, `<<` or the negation of an unsigned value may give a number that the type it is computed in does not hold, and the type it is then widened to would, as in `triple`. The editor offers both things to write as quick fixes. The second compiles to the same bytes, and any conversion or type written on the result says the same.

There is no warning where:

- What is known of the operands rules the wrap out: their ranges ([Ranged Integers](#ranged-integers)), the types they were cast from, and for `a - b` of unsigned values a comparison that says `b` is at most `a`.
- A constant is added or subtracted, as in `i + 1`: only the numbers at the very end of the type pass it.
- The wider type would not hold the number either: an unsigned `a - b` or `-a` that goes to an unsigned type. An unsigned type has no number below 0, however wide it is.
- Nothing is widened: arithmetic that stays in its type wraps, as hashes and checksums mean it to, and so does what a variable is given (`let v = a * a`, a `u8`).

A generic's body is asked once, where it is declared, and gets the warning where no number it could be given rules the wrap out.

<!-- spec:begin compile -->

```ents
func small(w: i32, h: i32) -> i64 => w * h                  // an i32 product: the one that is warned of
func area(w: i32, h: i32) -> i64 => (w as i64) * h          // an i64 product
func low_byte(a: u8, b: u8) -> u32 => (a * b) as u8         // wraps, and says so
func cells(w: u32#1000, h: u32#1000) -> u64 => w * h        // at most 998001: never wraps
func change(old: u8, new: u8) -> i32 => (new as i32) - old  // new - old would be 246 for -10

func gap(low: u32, high: u32) -> i64 {
  return 0 when high < low
  return high - low                                         // never below 0 here
}

test "a product or a difference is widened before it is computed" {
  assert small(100000, 100000) == 1410065408                // 10000000000 wraps as an i32
  assert area(100000, 100000) == 10000000000
  assert low_byte(16, 17) == 16                             // 272 wraps to 16
  assert cells(999, 999) == 998001
  assert change(20, 10) == -10
  assert gap(3, 10) == 7 && gap(10, 3) == 0
}
```

```warnings
w * h is computed as i32 and can wrap before it widens to i64
```

<!-- spec:end -->

A ranged value reaches a narrower type with nothing lost, at a `let`, an argument, a return or a field:

<!-- spec:begin compile -->

```ents
type Pixel = (r: u8, g: u8, b: u8)

func checksum(sum: u16) -> u8 {
  let c: u8 = (256 - (sum % 256)) % 256        // a u16#256: every value is a u8
  return c
}
func high(x: u32) -> u8 => x >> 24             // a u32#256
func low(x: u64) -> u8 => x & 255              // a u64#256: i32.wrap_i64
func small(x: u32) -> i8 => x & 127            // a u32#128 is an i8
func gray(v: u32) -> Pixel => Pixel(v >> 24, v >> 24, v >> 24)

test "a ranged value converts to a type that holds its range" {
  assert checksum(0x1234) == 0xCC
  assert high(0xAB000000) == 0xAB
  assert low(0x1FF) == 0xFF
  assert small(0xFF) == 127
  assert gray(0x80000000).g == 128
}
```

```ents
func plus(sum: u16) -> u8 => 1 + sum % 256     // a u16#257
func signed(x: u32) -> i8 => x & 255           // a u32#256: 128 to 255 are no i8
func half(x: u64) -> f32 => x & 255            // a u64 is no f32, ranged or not
func view(s: []u32#4) -> []u8 => s             // memory keeps its layout
```

```errors
cannot assign u16#257 to u8
cannot assign u32#256 to i8
an integer never becomes a float implicitly: write (x & 255) to f32
cannot assign []u32#4 to []u8
```

<!-- spec:end -->

A struct, tuple or fixed array value that already exists is never widened: a `(i32, i32)` is not a `(i64, i64)` (`cannot convert (i32, i32) to (i64, i64) implicitly: convert its fields`), a `(x: i8, y: i8)` no `(x: i32, y: i32)`, and a `[3]u8` no `[3]u32` ([9.2](#structural-coercion)); write the literal, `(t.0, t.1)` or `[v[0], v[1], v[2]]`, whose elements widen one by one. A range is no width: a `(u32#8, u32)` is given for a `(u32, u32)` as it is. With `a: u8`, `let t: (i64, i64) = (a, 1000)` widens `a` and gives `1000` the type `i64`. In `[a, 1000]` the `1000` meets `u8` first, just as in `if p { a } else { 1000 }`. Give one element the wider type, as in `[a, 1000:i64]` or `[a:i64, 1000]`.

Widening converts values, not memory seen through a pointer or slice: a `u8` is a `u16`, but a `[]u8` is not a `[]u16`, nor a `*u8` a `*u16`. The elements have to be laid out the same ([9.2](#structural-coercion)).

<!-- spec:begin compile -->

```ents
func pair(t: (i32, i32)) -> (i64, i64) => t
func view(s: []u8) -> []u16 => s
```

```errors
cannot convert (i32, i32) to (i64, i64) implicitly: convert its fields
cannot assign []u8 to []u16
```

```ents
func row(a: u8) -> [2]i64 => [a, 1000:i64]
func widened(a: u8) -> [2]i64 => [a:i64, 1000]
func fields(a: u8) -> (i64, i64) => (a, 1000)

test "array elements agree and tuple fields are independent" {
  assert row(7)[1] == 1000
  assert widened(7)[0] == 7
  assert fields(7).1 == 1000
}
```

```ents
func bad(a: u8) { let v: [2]i64 = [a, 1000] }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(1000) to u8
```

```ents
func pair(t: (i32, i32)) -> (i64, i64) => (t.0, t.1)    // a literal: each element widens

test "a tuple literal widens element by element" {
  let (a, b) = pair((-1, 2))
  assert a == -1
  assert b == 2
}
```

<!-- spec:end -->

#### Every Implicit Conversion

This is the whole list. Each conversion applies wherever a value meets a declared type (the places listed above), and a name for a type ([2.11](#211-type-names)) converts as the type it names.

| From | To | Notes |
|------|----|-------|
| a narrower number | a wider number of the same kind that holds all its values | [Implicit Widening](#implicit-widening) |
| `u32#N` | `u32#M` with M ≥ N, and what `u32` widens to | the same for each unsigned type; a plain unsigned type is bounded by its width, so a `u8` is a `u32#256`, and a ranged value of a narrower unsigned type is a wider one whose bound is at least its own: a `u8#8` is a `u32#8` |
| `u32#N` | any integer type that holds 0 through N - 1 | narrower or signed: a `u32#256` is a `u8`, a `u32#128` an `i8`, a `u64#16` a `u8#16`; the same for each unsigned type, and never a float ([Implicit Widening](#implicit-widening)) |
| a numeric literal type | a concrete type of the same kind that fits every value | [Comptime Literal Promotion](#comptime-literal-promotion) |
| `*mut T`, `[]mut T`, `[*]mut T` | `*T`, `[]T`, `[*]T` | mutable to const ([Mutability](#mutability)); inside, a const pointer's target converts as a const slice's element does (below): a `*mut *mut u8` is a `**u8`. A `*mut [N][M]T` is a `*[N][M]T` ([Nesting](#nesting)) |
| `*[N]T` | `[]T` | the slice of its N elements; `*mut [N]T` gives a `[]mut T` or a `[]T` ([9.5](#95-array-type-conversions)) |
| `*[N]T` | `[*]T` | the same address; a `*mut [N]T` gives a `[*]mut T` or a `[*]T` |
| `*[!]T` | `[*]T` | the same address; a `*[!]T` becomes a `[]T` only explicitly, `cstr(z)` |
| `[*]T` | `*T` | a pointer to the element it points at; a `[*]mut T` gives a `*mut T` or a `*T`, and a `[*]T` only a `*T`, as `mut` never comes back |
| `([*]T, u32)`, `(*[N]T, u32)` | `[]T` | a pointer and a length make a slice ([9.4](#94-slice-construction)); with a `[*]mut T` or a `*mut [N]T` first, a `[]mut T` too |
| `*T`, `[]T` | `?*T`, `?[]T` | the same bits: a plain pointer is never 0, so never none (a `[]T` at address 0, an empty `(0, 0)`, is none, [Optional Types](#optional-types)); any of the conversions above can end in an optional, and drop `mut` on the way: `*[4]u8` → `?[]u8`, `*mut T` → `?*T`, `[]mut T` → `?[]T` |
| the literal `none` | any optional | none ([Optional Types](#optional-types)) |
| a string literal | `[]u8`, `*[N]u8` (N its length), `[*]u8`, `*[!]u8`, and their optionals | laid out in memory ([String Literals](#string-literals)) |
| an array literal | `[N]T`, `*[N]T` (a `*[N][M]T` too), `*[!]T`, `[]T`, `[*]T` and their optionals | in registers for `[N]T`, laid out in memory for the rest ([2.4](#24-fixed-arrays-value-type)). For a `*[!]T` it is laid out with one element of zeros after it, so `data shorts: *[!]u16 = [1, 2, 3]` has `cstr_len` 3, and an element of zeros in the literal ends it early |
| a tuple literal | a struct or tuple type | by name where it has names, by position where not ([2.8](#struct-constructors)), each element converted |
| `[]T`, and what converts to a `[]T` | `[]U`, const, when each `T` is read in memory as a `U` is | `[]mut []mut u8` → `[][]u8`, `[]u32#4` → `[]u32`, `*[4]u32#4` → `[]u32`, `[]*mut u8` → `[]*u8`. A const pointer to a number, a pointer, a tuple or a fixed array does the same (`*u32#4` → `*u32`, `**mut u8` → `**u8`, `*[2]u32#4` → `*[2]u32`); a `*mut` keeps its target type (`*mut u32#4` is no `*mut u32`), and so does a many-pointer (`[*]u32#4` is no `[*]u32`), and `[](x: i8, y: i8)` is no `[](x: i32, y: i32)`, whose elements are wider in memory |

The row for slices of other elements gives a const slice only: a mutable slice or many-pointer keeps its element type, also when it is made from a `*mut [N]T`, since what is written through it must be a value of that type: a `[]mut u32#4` (or a `*mut [4]u32#4`) is no `[]mut u32`, and a `[]mut []mut u8` no `[]mut []u8`. Otherwise a pointer's target type does not change, but for the outer `mut` and the const conversions above: `*[8]u8` is no `*[4]u8`, `*[4]u8` no `*u8`, and `*u8` no `*u16`. Function types convert only to the same function type.

<!-- spec:begin compile -->

```ents
func ranged(s: []mut u32#4) -> []mut u32 => s
func rows(s: []mut []mut u8) -> []mut []u8 => s
func cells(p: *mut [4]u32#4) -> [*]mut u32 => p
func read(s: []mut u32#4) -> []u32 => s           // OK: a const slice
```

```errors
cannot assign []mut u32#4 to []mut u32
cannot assign []mut []mut u8 to []mut []u8
cannot assign *mut [4]u32#4 to [*]mut u32
```

```ents
func first(p: **u8) -> u8 => p.*.*
func read(p: *u32) -> u32 => p.*
func write(p: *mut u32) { p.* = 9 }

func f(p: *mut *mut u8) -> u8 => first(p)          // **mut u8 -> **u8, under a const pointer
func g(p: *u32#4) -> u32 => read(p)                // *u32#4 -> *u32
func h(p: *mut u32#4) { write(p) }                 // refused: a write could break the range
```

```errors
argument 1: cannot assign *mut u32#4 to *mut u32
```

```ents
func cell(p: [*]mut u8) -> *mut u8 => p            // as writable as it was
func seen(p: [*]mut u8) -> *u8 => p                // mut dropped
func back(p: [*]u8) -> *mut u8 => p                // refused: mut never comes back
```

```errors
cannot assign [*]u8 to *mut u8
```

<!-- spec:end -->

Each row is one conversion, applied once: the rows do not chain. A `*[1]u32` is no `*u32` (that would be `*[1]u32` → `[*]u32` → `*u32`; write `&p[0]`), and a `*[4]u32` is no `?*u32`. Two steps go with any one row: dropping the outer `mut`, and ending in an optional. So a `*mut [4]u8` is a `[*]u8`, a `[]u8` and a `?[]u8`, a `[*]mut u8` is a `*u8` and a `?*u8`, and a `*mut u32` is a `?*u32`. An optional converts to the optional of what its plain type converts to, and none stays none: `?[]mut u8` → `?[]u8`, `?*mut T` → `?*T`, and `?*[4]u32` → `?[]u32` or `?[*]u32`.

<!-- spec:begin compile -->

```ents
data bytes = mut [1:u8, 2, 3, 4]
data word: *[!]u8 = "hey"
data shorts: *[!]u16 = [1, 2, 3]       // laid out with a zero u16 after it

func sum(s: []u8) -> (total: u32) {
  total = 0
  for b in s { total += b }
}
func first(p: [*]u8) -> u8 => p[0]
func peek(p: *u8) -> u8 => p.*
func size(s: ?[]u8) -> u32 => if let t = s { t.len } else { 0 }

test "pointers and slices convert where nothing is lost" {
  assert sum(bytes) == 10              // *mut [4]u8 to []u8: const, with a length of 4
  assert first(bytes) == 1             // *mut [4]u8 to [*]u8
  let many: [*]mut u8 = bytes          // *mut [4]u8 to [*]mut u8
  assert peek(many) == 1               // [*]mut u8 to *u8
  assert size(bytes) == 4              // to an optional slice
  assert size(none) == 0               // none is none
  assert sum((bytes.ptr, 2)) == 3      // a pointer and a length make a slice
  assert first(word) == 104            // *[!]u8 to [*]u8
  assert cstr_len(shorts) == 3
}
```

<!-- spec:end -->

Each refusal says what is missing, and the fix writes it:

<!-- spec:begin compile -->

```ents
func many(s: []u8) -> [*]u8 => s
func one(p: *[4]u8) -> *u8 => p
func open(p: [*]u8) -> []u8 => p
func scan(z: *[!]u8) -> []u8 => z
func shrink(p: *[8]u8) -> *[4]u8 => p
func flip(x: i32) -> u32 => x
func lose(x: i64) -> f64 => x
func known(p: ?*u8) -> *u8 => p
```

```errors
cannot assign []u8 to [*]u8
cannot assign *[4]u8 to *u8
cannot assign [*]u8 to []u8
cannot assign *[!]u8 to []u8
cannot assign *[8]u8 to *[4]u8
cannot assign i32 to u32
an integer never becomes a float implicitly: write x to f64
cannot assign ?*u8 to *u8: it may be none — resolve it with 'if let' or '??' first
```

```ents
data bytes = [1:u8, 2, 3, 4, 5, 6, 7, 8]

func many(s: []u8) -> [*]u8 => s.ptr                      // the pointer, without the length
func one(p: *[4]u8) -> *u8 => &p[0]                       // the address of an element
func open(p: [*]u8, n: u32) -> []u8 => (p, n)             // a length the caller vouches for
func scan(z: *[!]u8) -> []u8 => cstr(z)                   // the length, scanned for
func shrink(p: *[8]u8) -> *[4]u8 => p as *[4]u8           // a cast: the first four
func flip(x: i32) -> u32 => x as u32
func lose(x: i64) -> f64 => x to f64
func known(p: ?*u8, other: *u8) -> *u8 => p ?? other

test "each fix says what the conversion could not" {
  assert many(bytes)[7] == 8
  assert open(bytes.ptr, 3).len == 3
  assert shrink(bytes)[3] == 4
  assert one(shrink(bytes)).* == 1
  assert flip(-1) == 4294967295
  assert lose(-3) == -3.0
  assert known(none, bytes.ptr).* == 1
}
```

<!-- spec:end -->

#### Comptime Literal Promotion

The [three rules of inference](#33-variables) apply to a number, a `def` naming it and an expression made of them. Messages show the values, as in `int(300)`, `int(1|2)` and `float(1.5)`. A literal takes only a type of its own kind. A float literal rounds once to nearest, ties to even. A decimal past the largest finite `f64` is a syntax error. A decimal that rounds past the largest finite `f32` cannot be given that type.

<!-- spec:begin compile -->

```ents
func a() -> f32 => 1.0 + 42.0
func b() -> f32 => 1.0 + 16777216.0  // ERROR: the sum is not exact in f32
func c() -> f32 => 16777217          // ERROR: write a float literal
func d() -> u8 => 255 + 1            // ERROR: 256 is no u8
func e(x: f32) -> f32 => x * 3.5e38  // ERROR: the literal overflows f32
func f() -> f32 => 3.5e38            // ERROR: past the largest f32
func g() -> f32 => 3.4028234e38      // OK: the largest f32
func h() -> f32 => 3.4028235677973366e38  // OK: nearest the largest f32, as written
```

```errors
cannot assign float(16777217) to f32: not exactly representable
integer literal at f32: write 16777217.0
cannot assign int(256) to u8
cannot assign float(3.5e+38) to f32
cannot assign float(3.5e+38) to f32
```

```ents
func f() -> f64 => 1.0e309
```

```errors
1.0e309 is no number: it is beyond the largest finite f64
```

<!-- spec:end -->

An operator on literal types uses exact integers or `f64` arithmetic. Every intermediate result must fit the type the expression meets, even when the compiler emits one constant. For arithmetic in `f32`, give an operand that concrete type.

<!-- spec:begin compile -->

```ents
def big = 33554432.0
func e() -> f32 => 1.0 * 8388608.0 * 4.0
func f() -> f32 => 1.0 * big
func g() -> f32 => 16777216 + 1
func h() -> f32 => 1.0 * (8388608.0 * 4.0)
```

```errors
integer literal at f32: write the literals it is made of as floats
```

<!-- spec:end -->

**Integer literals stay integers.** `7 / 2` gives 3. To convert the quotient, write `(7 / 2) to f64`. To divide as floats, write `7.0 / 2.0`. Where a float is wanted, `7 / 2` is an error that says so: `integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction`. Only a literal by itself is written out (`2` is `write 2.0`), since the value of an expression may be another of floats. With `k: i32`, write `k to f64 * 0.5` for a floating-point product.

<!-- spec:begin compile -->

```ents
func third() -> f32 {
  let x: f32 = 1.0:f32 / 3.0   // division in f32
  return x
}

func big() -> i64 {
  let x: i64 = 5000000000 + 1
  return x
}

func halves(n: i32) -> f64 => n to f64 * 0.5

test "a constant takes the type it meets" {
  assert third() == 1.0:f32 / 3.0:f32
  assert big() == 5000000001
  assert halves(5) == 2.5
  let h: f64 = (7 / 2) to f64         // an integer division: 3, as an f64
  assert h == 3.0
  assert 7.0 / 2.0 == 3.5 && 7 / 2 == 3
  assert (7 / 2) to f64 != 3.5
  assert 1.0 + (7 / 2) to f64 == 4.0
}
```

<!-- spec:end -->

What the compiler proves from a constant (an index in bounds, a range, the count of a loop) it proves from its value: `for k in n / 4` with `def n = 8` counts to 2, so `k` is a `u32#2`.

Each integer literal and each intermediate result must be in range. For example, `(127 * 7) / 127` gives 7, but the product 889 prevents its use as an `i8`. The checks are the same whether the expression runs or is folded. A typed constant is checked in the same way, against its own type: `200:u8 + 100` is an error, as 300 is no `u8` ([4.1](#constants-do-not-wrap)). A `def` stands for its expression at each use.

<!-- spec:begin compile -->

```ents
def page = 64 * 1024

func a() -> u32 => 2 - 3                // ERROR: -1 is no u32
func b() -> u32 => (0 - 1) + 1   // ERROR: -1 is no u32
func c() -> u8 => 300 - 100   // ERROR: 300 is no u8
func d() -> u16 => page / 2   // ERROR: 65536 is no u16
func e() -> u32 => 5000000000 - 4999999999   // ERROR: both operands exceed u32
func f() -> u8 => 200 + 100             // ERROR: 300 is no u8
```

```errors
cannot assign int(-1) to u32
cannot assign int(-1) to u32
cannot assign int(300) to u8
cannot assign int(65536) to u16
cannot assign int(5000000000) to u32
cannot assign int(4999999999) to u32
cannot assign int(300) to u8
```

```ents
def n = 8
data two = [7:u32, 9]

func one() -> u32 => 3 - 2
func ones() -> u32 => 0xffffffff:u32 - 0xfffffffe:u32     // a u32 difference: 1
func seven() -> i16 => (127 * 7) / 127             // 889 on the way, 7 in the end
func wraps(x: u8) -> u8 => x + 100                 // a value wraps at run time
func typed() -> u8 => 200:u8 + 55                  // a typed constant does not: 255
func mixed() -> u32 => 255:u8 + 2:u32              // a u32 sum: 257
func meant() -> u8 => 300 as u8                    // a cast is how it is meant: 44
func quarter() -> (total: u32) {
  total = 0
  for k in n / 4 { total += two[k] }    // k is a u32#2: two[k] needs no check
}
func passes() -> (count: u32) {
  count = 0
  for i in 2 - 3 { count += 1 }         // the count -1: no pass
}

test "a constant is its exact value" {
  assert one() == 1 && ones() == 1 && seven() == 7
  assert wraps(200) == 44
  assert typed() == 255 && mixed() == 257 && meant() == 44
  assert quarter() == 16
  assert passes() == 0
}
```

<!-- spec:end -->

An `if` of literals keeps their union. Each result of an operation on that union has to fit, even when only one of the branches runs.

<!-- spec:begin compile -->

```ents
func f(c: bool) -> i32 {
  let v = if c { 1 } else { 1073741824 }
  return v
}
func g(c: bool) -> i64 => 2147483647 + (if c { 0 } else { 1 })
func h() -> i32 => -2147483648
func half() -> f64 => ((2147483647:i64 + 1) / 2) to f64            // 1073741824.0
func bits(p: bool) -> i32 => (if p { 0 } else { 1 }) + (if p { 0 } else { 2 }) + (if p { 0 } else { 4 })

test "an if of literals keeps both possibilities" {
  assert f(false) == 1073741824
  assert g(true) == 2147483647 && g(false) == 2147483648
  assert h() == -2147483648
  assert half() == 1073741824.0
  assert bits(false) == 7 && bits(true) == 0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f(p: bool) -> u8 => (if p { 127 } else { 128 }) * 2 / 2   // 256 in the product
```

```errors
cannot assign int(254|256) to u8
```

<!-- spec:end -->

Literal integer arithmetic is exact within the [literal value bounds](#33-variables). `(0 - 1) >> 1` is -1. A complement `~x` is `-x - 1`, so an unsigned mask needs its type before the complement. A rotation needs a width and uses the default for a literal operand.

<!-- spec:begin compile -->

```ents
func all_but_low(x: u32) -> u32 => x & ~1:u32      // the u32 0xFFFFFFFE
func wider(x: u32) -> i64 => x as i64 & ~1                // -2: an i64 operation
func all_but_byte(x: u32) -> u32 => x & ~0xff:u32      // the mask 0xFFFFFF00
func shifted(p: bool) -> u32 => (if p { 1 } else { 2 }) >> 32
func minus_one() -> i32 => ~0                      // exactly -1
func turned() -> i32 => 1 <<< 1                    // an i32 rotation, no constant

test "a complement is exact, and a mask is typed" {
  assert all_but_low(0xFFFFFFFF) == 0xFFFFFFFE
  assert wider(0xFFFFFFFF) == 0xFFFFFFFE
  assert all_but_byte(0x1234) == 0x1200
  assert shifted(true) == 0 && shifted(false) == 0
  assert minus_one() == -1
  assert turned() == 2
}
```

```ents
func a() -> u32 => ~0                   // -1
func b() -> u32 => (0 - 1) >> 1         // -1 shifted keeps its sign: -1
func c() -> u32 => 3 << 31              // 6442450944
func d() -> u32 => ~0 << 12             // -4096: write 0xFFFFF000
func e() -> u8 => 1 <<< 1               // an i32
func f(x: u32) -> u32 => x & ~7         // -8 does not fit u32
```

```errors
cannot assign int(-1) to u32
cannot assign int(-1) to u32
cannot assign int(6442450944) to u32
cannot assign int(-4096) to u32
cannot assign i32 to u8
cannot assign int(-8) to u32
```

<!-- spec:end -->

A tuple of literals takes a type field by field. Give a field a type if its values need more than the default.

<!-- spec:begin compile -->

```ents
func pick(c: bool) -> i64 {
  let v: i64 = if c { -2147483648 } else { 2147483648 }   // an i64: 2147483648 isn't an i32
  return v
}

func step(d: i32) -> (i32, i32) {
  let (dx, dy) = if d == 0 { (1, 0) } elif d == 1 { (0, 1) } else { (-1, -1) }   // dx and dy are i32s
  return (dx, dy)
}

func flag(p: bool) -> u32 => if p { 1 } else { 0 }   // a u32: it holds 1 and 0

test "literal branches take a written type or the default" {
  assert pick(false) == 2147483648
  assert flag(true) == 1 && flag(false) == 0
  let (dx, dy) = step(5)
  assert dx == -1
  assert dy == -1
}
```

<!-- spec:end -->

An integer that exceeds the default `i32` needs a written type.

<!-- spec:begin compile -->

```ents
global g = 10000000000 * 10000000000

func f() -> i64 {
  let a = 18446744073709551616
  let b = 2 << 63
  return 0
}
```

```errors
cannot assign int(100000000000000000000) to i32
cannot assign int(18446744073709551616) to i32
cannot assign int(18446744073709551616) to i32
```

<!-- spec:end -->

Once a value has a type, it converts only as values do. A `let` without a type gives a constant its default type ([3.3](#33-variables)), and from then on it is a value of that type, whatever it is used as: `let z = 1.3` is an `f64`, which no `f32` holds, and `let n = 1` an `i32`, which is no `u8`. Write the type, `let z: f32 = 1.3`, or name the constant with a `def`, which keeps it a constant. Where a value is refused for the type such a variable gave it, the error names the variable and the `let` to write: where it is assigned, given as an argument or returned, alone or in arithmetic; where it meets an operand of another type; and in a generic, where it meets a value of a type parameter.

<!-- spec:begin compile -->

```ents
func narrow(x: u8) -> u8 => x

func f() -> f32 {
  let z = 1.3            // an f64
  let a: f32 = z
  return a
}

func g() -> u8 {
  let n = 1              // an i32
  return narrow(n)
}

func scale(x: f32) -> f32 {
  let k = 0.5            // an f64, so x * k is one
  return x * k
}

func next(i: u32) -> u32 {
  let step = 1           // an i32, which meets a u32
  return i + step
}

func half(comptime T: float, x: T) -> T {
  let k = 0.5            // an f64, which is no T
  return x * k
}
```

```errors
cannot assign f64 to f32: 'z' is an f64, as its let writes no type: write let z: f32 = 1.3
argument 1: cannot assign i32 to u8: 'n' is an i32, as its let writes no type: write let n: u8 = 1
cannot assign f64 to f32: 'k' is an f64, as its let writes no type: write let k: f32 = 0.5
mismatched operands for '+': i32 and u32 ('step' is an i32, as its let writes no type: write let step: u32 = 1)
'*' cannot be applied to T and f64: 'k' is an f64, as its let writes no type: write let k: T = 0.5
```

The error says nothing of a `let` whose constant is no value of the type wanted (`let n = 300` for a `u8`), nor where the value refused is of another type than the variable, nor where a range or a brand is wanted. It names what gave the value its type: what else the `let` written so asks for, an assignment of a larger number or a shift by more than its width, is said once it is written.

```ents
def one = 1
def z = 1.3

func narrow(x: u8) -> u8 => x

test "a def keeps a constant a constant" {
  let a: f32 = z
  assert a == 1.3:f32
  assert narrow(one) == 1
}
```

<!-- spec:end -->

#### Type Errors

Each of these is an error, with the fix it names:

<!-- spec:begin compile -->

```ents
func a(x: i64, y: f32) -> f32 => x + y    // an integer and a float
func b(x: i32, y: u64) -> u64 => x + y    // no integer type holds both
func c(x: i32, y: u64) -> bool => x < y   // the same goes for comparisons
func d(x: i64) -> i32 => x                // narrowing
func e(f: bool, n: i32) -> i32 => f + n   // a bool is no number
func g(x: f64) -> f64 => x % 2.0          // % and the bitwise operators need integers
```

```errors
an integer never becomes a float implicitly: write x to f32
mismatched operands for '+': i32 and u64 (write a cast, as in x as T)
mismatched operands for '<': i32 and u64 (write a cast, as in x as T)
cannot assign i64 to i32
'+' cannot be applied to bool: cast it to an integer first
'%' needs integer operands, not f64
```

```ents
func a(x: i32, y: f32) -> f32 => x to f32 + y
func b(x: i32, y: u32) -> i32 => x + y as i32
func c(x: i32, y: u32) -> bool => x < 0 || x as u32 < y    // a negative x is below every u32
func d(x: i64) -> i32 => x to i32
func e(f: bool, n: i32) -> i32 => f as i32 + n
func g(x: f64) -> f64 => x - 2.0 * (x / 2.0).trunc()

test "a cast says which conversion is meant" {
  assert a(2, 0.5) == 2.5
  assert b(-5, 3) == -2
  assert c(-1, 0)
  assert !c(5, 3)
  assert d(4294967297) == 1
  assert e(true, 1) == 2
  assert g(7.5) == 1.5
}
```

<!-- spec:end -->

When operands disagree, the message lists distinct types in alphabetical order and suggests a cast.

#### Explicit Casts

Use `to` to convert a value to a number or an integer to a pointer. It does whatever the type pair needs, including nothing. Wherever `as` or an implicit conversion can give that number type, `to` works too. Use `as` to promise an implicit conversion or a view of the same register. `asbits` belongs with `as` because it keeps the bits and changes only the register kind, emitting one `reinterpret` instruction. Use `within` to truncate a float toward zero and saturate at the integer limits, with NaN giving zero.

| From → to | Form | Wasm |
|---|---|---|
| Any implicit conversion, including a range that fits | implicit, `x as T` or (for numbers) `x to T` | Same as [implicit widening](#111-widening-instructions-implicit) |
| Integer → wider integer, extended by the source's sign | `a as u64` or `a to u64` | None within 32 bits, otherwise `i64.extend_i32_s` or `_u`, extending into high limbs for wide integers |
| `f32` → `f64` | implicit, `x as f64` or `x to f64` | `f64.promote_f32` |
| Integer → same width with a different sign | `x as u32` or `x to u32` | Same bits |
| Integer of at most 32 bits → narrower integer | `x as u8` or `x to u8` | Low bits, normalized where read with `i32.and`, `i32.extend8_s` or `i32.extend16_s` |
| `bool` → integer | `b as u32` or `b to u32` | 0 or 1, extended if needed |
| Pointer → integer or pointer, integer of at most 32 bits → pointer | `p as u32`, `n as *u8`, `p as *u32` | The address is a `u32`, extended for wider integers |
| A function type's value → integer, integer of at most 32 bits → function type | `f as u32`, `f to u64`, `n as F`, `(big to u32) as F` | The value is an `i32`, as an address is, extended for wider integers |
| Integer wider than 32 bits → pointer | `big to *u8` | `i32.wrap_i64` after dropping any higher limbs |
| 64-bit integer → integer of at most 32 bits | `big to u32`, `big to u8` | `i32.wrap_i64`, then the narrow view if needed |
| Wide integer → fewer limbs | `big to u64` | `drop` high limbs, then wrap if needed |
| Integer of at most 64 bits or `bool` → float | `n to f64` | `f32.convert_i32_s`, `f64.convert_i64_u` and their other widths and signs, rounded to nearest |
| `f64` → `f32` | `d to f32` | `f32.demote_f64`, rounded to nearest |
| Float → integer of at most 64 bits | `f to i32`, `f to u8` | `i32.trunc_f64_s` and variants, then the narrow view if needed |
| Float ↔ integer of equal width (32 or 64 bits) | `f asbits u64`, `u asbits f32` | `i64.reinterpret_f64`, `f32.reinterpret_i32` and their other widths |
| Float → 32- or 64-bit integer | `f within i32` | `i32.trunc_sat_f64_s` and variants |

A pointer and a function type's value are no float, and convert to or from one through `u32`: `p to f32` is `cannot cast *u8 to f32: an address is no float — cast through u32, (p as u32) to f32`, and `f to f32` with `f: (u32) -> u32` is `… a function type's value is no float — cast through u32, (f as u32) to f32`. A function type converts implicitly to nothing but itself.

Where a range already fits, the implicit row applies first. A view adds no conversion instruction beyond what an implicit conversion would do. A narrower integer may still need normalization where its bits are read ([9.3](#93-wasm-type-mapping)). There is no saturating instruction for 8 or 16 bits. To keep the low byte after saturating to 32 bits, write `(f within u32) as u8`.

A primitive type, an alias for one and a type parameter have no constructor. Write `x to u32` for an `i64`, or `x as u32` for an `i32`. A capitalised name with arguments can be a [struct constructor](#struct-constructors).

All four [reserved keywords](#14-reserved-keywords) follow a postfix expression and take a type. A second conversion, a postfix operator or an annotation needs parentheses, as in `(x to f32) asbits u32`, `(x as u32).double()` and `(0.1:f32) as f64`. Every binary operator binds more loosely, so `n to f64 * y` means `(n to f64) * y`.

A prefix operator applies to the result. Before a name or a parenthesized expression, `-x to i32` means `-(x to i32)` and `-(x + 1) to f32` means `-((x + 1) to f32)`. This holds even when `x` is a comptime parameter. Directly before a number literal, the minus belongs to the literal. Thus `-1.5 to u8` converts `-1.5`, just like `(-1.5) to u8`, and both are errors.

<!-- spec:begin compile -->

```ents
func wide(x: u8) -> u32 => x to u32
func sign(x: i32) -> u32 => x to u32
func address(x: u64) -> *u8 => x to *u8
func word(x: f32) -> u32 => x asbits u32
func signed(x: f64) -> i32 => x within i32
func byte(big: u64) -> u8 => big to u8
func low(n: u32) -> u8 => n as u8
func product(a: u32, b: u32) -> u64 => a as u64 * b

test "the four conversions" {
  assert wide(255) == 255
  assert sign(-1) == 0xffffffff
  assert address(0x100000001) as u32 == 1
  assert word(-0.0) == 0x80000000
  assert ((0x3ff0000000000000:u64) asbits f64) == 1.0
  assert signed(1.0e30) == 2147483647
  assert signed(-2.9) == -2
  assert signed((0x7ff8000000000000:u64) asbits f64) == 0
  assert byte(0x100000101) == 1
  assert low(257) == 1
  assert product(65536, 65536) == 4294967296
}
```

```ents
func wrap(x: u64) -> u32 => x as u32
func real(x: i32) -> f64 => x as f64
func whole(x: f32) -> i32 => x as i32
func single(x: f64) -> f32 => x as f32
func address(x: u64) -> *u8 => x as *u8
func wrong(x: f64) -> u32 => x asbits u32
func small(x: f64) -> i8 => x within i8
func slot(x: f64) -> u32#8 => x within u32#8
```

```errors
x as u32 on a u64 drops its high 32 bits: write x to u32
x as f64 on an i32 changes the kind of number: write x to f64
x as i32 on an f32 changes the kind of number: write x to i32
x as f32 on an f64 rounds to f32: write x to f32
x as *u8 on a u64 drops its high 32 bits: write x to *u8
cannot cast f64 to u32 with asbits: asbits needs a float and an integer of the same width
x within i8 on an f64 has no wasm instruction: saturate to 32 bits, then to i8's range, max(min(x within i32, 127), -128) as i8
x within u32#8 on an f64 has no wasm instruction: saturate to u32, then to u32#8's range, min(x within u32, 7)
```

Saturating to a narrow type is two steps: `within` to 32 bits, then `min` and `max` to the type's range. The `min` of an unsigned number with a constant is in range by itself, so `min(x within u32, 255)` is a `u8` with no cast; a signed type has no range, and takes an `as`, a free view. Narrowing the 32-bit result alone would wrap, as `to` does. A ranged type is reached the same way: wasm saturates to the limits of the whole type, not to a range, so `x within u32#8` is refused, and `min(x within u32, 7)` is a `u32#8` by itself:

```ents
func byte(x: f64) -> u8 => min(x within u32, 255)
func small(x: f64) -> i8 => max(min(x within i32, 127), -128) as i8
func wrapped(x: f64) -> u8 => x to u8
func slot(x: f64) -> u32#8 => min(x within u32, 7)

test "saturating to a narrow type" {
  assert slot(100.0) == 7 && slot(-1.0) == 0 && slot(3.9) == 3
  assert byte(300.0) == 255
  assert byte(-5.0) == 0
  assert wrapped(300.0) == 44     // to truncates, then wraps
  assert small(-300.0) == -128
  assert small(-5.5) == -5
}
```

```ents
func double(x: u32) -> u32 => x * 2

func a(x: i32) -> u32 => (x as u32).double()
func c(x: u32) -> i32 => -x as i32             // -(x as i32)
func d(x: u32) -> bool => x as i32 < 0          // (x as i32) < 0: the top bit
func e(x: f64) -> u32 => x.floor() to u32      // a method call is a postfix expression

test "as binds tighter than every binary operator" {
  assert a(3) == 6
  assert c(5) == -5
  assert d(0x80000000)
  assert e(2.7) == 2
}
```

<!-- spec:end -->

A cast converts the value of its operand, so a numeric literal type must first fit its [default](#33-variables) (`i32` or `f64`), even when the compiler folds the cast.

**Float to integer with `to`.** Truncation is toward zero. The truncated value has to fit the wasm integer the target is held in: an `i32` for a signed target of 32 bits or fewer, a `u32`'s range for an unsigned one, and 64 bits for `i64` and `u64`. NaN, an infinity, or a value outside that range traps (wasm's `trunc` instructions, [11.2](#112-explicit-cast-instructions)). With `x: f64` holding 3000000000.0, `x to i32` traps and `x to u32` is 3000000000. A target of 8 or 16 bits is truncated to 32 bits first and then keeps its low bits as an integer cast does. With `x` holding 300.0, `x to u8` is 44. With `x` holding -1.0 the cast traps, while -0.5 truncates to 0. Compare before a cast that may be out of range: `if x >= 0.0 && x < 256.0 { x to u8 }`.

A numeric cast of a constant is computed when the program is compiled, with the value the run-time cast gives: `300 as u8` is the constant 44, `-1 as u32` is 4294967295. It is a constant wherever one is wanted: a global's initializer, a `def`'s value (`def four = 4 as u32`), a length (`*[4 as u32]u8`, and `*[300 as u8]u8` is a `*[44]u8`), a range bound (`u32#(4 as u32)`) and a comptime argument (`scaled(4 as u32, x)`, `Buf(8 as u32, u8)`). For a float literal type every truncated value must fit the target type. Thus `(-1.5) to u8` is an error. A concrete float follows the run-time conversion above, even when its value is known. Both `(300 to f32) to u8` and `(300.5:f64) to u8` give 44, and `floor(-1.5) to u8` traps at run time.

A cast to a pointer yields an address. It ends constant evaluation, even when the address is cast back to a number. A wasm32 address has 32 bits. For example, `((4294967297:i64) to [*]u8) as u64` is 1.

<!-- spec:begin compile -->

```ents
func quotient(p: bool) -> f64 => ((if p { 5000000000:i64 } else { 7 }) / 2) to f64

test "the operand is computed before the cast" {
  assert quotient(true) == 2500000000.0
  assert quotient(false) == 3.0
  assert (-1 as u32) == 4294967295
  assert (300 as u8) == 44
  assert (-5 as u8) == 251
  assert (-1.5 within u32) == 0
  assert (-(1.5) within i32) == -1
  assert (1.5 to i32) == 1
}
```

```ents
func large() -> i64 => 5000000000 as i64
func choice(p: bool) -> i64 => (if p { 5000000000 } else { 1 }) as i64
func divide(p: bool) -> f64 => ((if p { 5000000000 } else { 7 }) / 2) to f64
```

```errors
5000000000 doesn't fit i32: write 5000000000:i64, with no cast
5000000000 doesn't fit i32: write 5000000000:i64
5000000000 doesn't fit i32: write a type on the literals it is computed from
```

```ents
func byte(x: i32) -> u8 => x as u8
func signed(x: i32) -> i8 => x as i8
func low(x: i64) -> i32 => x to i32
func wide(x: i8) -> u64 => x as u64
func whole(x: f64) -> i32 => x to i32
func cut(x: f64) -> u8 => x to u8
func near(x: i64) -> f32 => x to f32
func bit(b: bool) -> u32 => b as u32
func address(p: *u8) -> u32 => p as u32

data cell = [7:u8]

test "a cast keeps low bits, extends by the source's sign, truncates floats" {
  assert byte(300) == 44
  assert byte(-1) == 255
  assert signed(200) == -56
  assert low(0x100000001) == 1
  assert wide(-1) == 18446744073709551615
  assert whole(-3.7) == -3
  assert cut(300.0) == 44
  assert near(16777217) == 16777216.0
  assert bit(true) == 1
  assert address(&cell[0]) == 8                // data starts at address 8 (9.0)
  assert (address(&cell[0]) as *u8).* == 7
}
```

```ents
def four = 4 as u32
func Buf(comptime n: u32, comptime T: type) -> type => (items: [n]T)

func first(p: *[4 as u32]u8) -> u8 => p[0]
func size(p: *[300 as u8]u8) -> u32 => p.len           // a *[44]u8
func pick(i: u32#(4 as u32)) -> u32 => i
func scaled(comptime k: u32, x: u32) -> u32 => x * k
func room(b: *Buf(8 as u32, u8)) -> u32 => b.items.len

data bytes: *[44]u8 = [0; 44]
data eight = mut [0:u8; 8]

test "a cast of a constant is a constant wherever one is wanted" {
  assert four == 4
  assert size(bytes) == 44
  assert scaled(4 as u32, 2) == 8
  assert room(eight as *Buf(8, u8)) == 8
}
```

<!-- spec:end -->

What a cast refuses:

- **To `bool`.** A bool is 0 or 1, and cutting a number down to a bit doesn't make one: write the comparison (`x != 0`). A pointer compares as its address, `(p as u32) != 0`, and an optional one with none, `p != none`. A bool casts to a number, and to itself.
- **Several values to or from one.** A pointer to a fixed array can supply the length of a slice with `as`, just as it can implicitly. A slice, a struct, a tuple and a fixed array held by value are several values. They are cast only to a type they convert to implicitly and are held the same way as (`s as []u8` for a `[]mut u8`); otherwise use `.ptr`, `.len` or the fields (`cannot cast []u8 to [*]u8`, `cannot cast P to Q`). The parts of a struct, a tuple or an array stay as they are, as where the value is assigned: `a as (u16, u16)` for a `(u8, u8)` is `cannot cast (u8, u8) to (u16, u16)`, and `v as [2]u16` for a `[2]u8` is refused the same way.
- **An optional slice or pointer to its plain form.** It may be none: `cannot cast ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first`. An optional pointer may be none too, so it casts to no plain pointer: `p as *u32` with `p: ?*u32` is `cannot cast ?*u32 to *u32: it may be none — resolve it with 'if let' or '??' first`. It casts to another optional pointer of its kind, and to no number and from none: whether it is none is part of it ([Optional Types](#optional-types)), so `p as u32` is `cannot cast ?*u32 to u32: it may be none`, and a number casts to a plain pointer only, `x as *u32`, which then widens. An optional slice casts to no number (`cannot cast ?[]u8 to u32`).
- **Between a pointer and a float.** An address is no float: `p as f32` is `cannot cast *u8 to f32: an address is no float — cast through u32, (p as u32) to f32`, and the same for a float to a pointer.
- **A function's name** to a number or an address: a function has no run-time value ([Function Types and Pointers](#function-types-and-pointers)).
- **Between a wide integer and a float**: `cannot cast u128 to f64: not supported yet`. *Not implemented.* Cast through `u64` or `i64` where the value fits one.

A cast to a ranged type (`x to u32#8`) takes what a cast to its plain type takes and gives the same value: with `x: u64`, `x to u32#8` keeps the low 32 bits, as `x to u32` does. It then gives that value the range with no check, except in `encantis test`, which checks the value it keeps ([12.5](#125-running-tests)). It says the value is in range, and the compiler takes the program's word for it, as it does for a many-pointer's index. An index it proves is not bounds-checked, so a wrong one reads or writes past the array. Write it only where the value is known to be in range (the library's `FixedVec` writes `(v.len - 1) as u32#n` after `assert v.len > 0`); otherwise compare, which narrows the range and is the check ([Ranged Integers](#ranged-integers)).

<!-- spec:begin compile -->

```ents
type P = (x: i32, y: i32)
type Q = (a: i32, b: i32)

func a(x: u32) -> bool => x as bool
func b(s: []u8) -> [*]u8 => s as [*]u8
func c(p: P) -> Q => p as Q
func d(x: u128) -> f64 => x to f64
func e(x: u64) -> u32 => u32(x)
func g(p: ?*u32) -> *u32 => p as *u32
func i(p: *u8) -> f32 => p as f32
func j(x: f64) -> *u8 => x as *u8
func k(p: *u8) -> bool => p as bool
func m(p: ?*u8) -> bool => p as bool
```

```errors
cannot cast u32 to bool: compare it instead (x != 0)
cannot cast []u8 to [*]u8
cannot cast P to Q
cannot cast u128 to f64: not supported yet
u32 is a primitive type, which has no constructor: to convert a value write x to u32
cannot cast ?*u32 to *u32: it may be none
cannot cast *u8 to f32: an address is no float
cannot cast f64 to *u8: an address is no float
cannot cast *u8 to bool: compare its address instead ((p as u32) != 0)
cannot cast ?*u8 to bool: compare it with none instead (p != none)
```

A function named after a primitive type is refused where it is declared, a nested one too:

```ents
func u32(x: u64) -> u32 => 7
func f() {
  func bool() {}
}
```

```errors
'u32' is a primitive type's name: a function cannot take it
'bool' is a primitive type's name: a function cannot take it
```

A second conversion, or a postfix operator after the type, needs the cast in parentheses:

```ents
func f(x: u16) -> u32 => x as u8 as u32
```

```errors
a value takes one conversion: write the first in parentheses, (x as u8) as u32
```

```ents
func f(x: u16) -> u32 => x as u8:u32
```

```errors
a value takes one conversion: write the first in parentheses, (x as u8):u32
```

```ents
type S = (out: u32, n: u32)
data a: *[1]S = [(out: -1:i32 as u32, n: 2)]
```

```errors
a value takes one conversion: write the first in parentheses, (-1:i32) as u32
```

<!-- spec:end -->

### 2.11 Type Names

`type Name = Type` gives a type a name. A `type` declaration stands at module level (in a function body it is a syntax error), and the name is a type identifier, which starts with a capital letter ([1.3](#13-type-identifiers)). The declarations of a module come in any order: a name can be used above the line that declares it, and names can refer to each other, also round to themselves through a pointer or a slice ([Types That Refer to Themselves](#types-that-refer-to-themselves)). A name is declared once in its module: a second `type` of the same name is refused (`'P' is already declared (first declared at 4:6)`), and the first stands ([How variants are named](#how-variants-are-named)). Another module has the name by importing it, where the declaration is exported, `export type Point = (x: f32, y: f32)` ([7.1](#types-of-another-file)). `type Name = extern (fields)` declares a struct with C's layout in memory ([C Layout](#c-layout-extern)); it can only be declared so, by name, and an import that writes it again writes `extern` too.

A name is not a new type (a brand is one, [2.13](#213-brands)). It is the type it names, wherever it is used: `type Meters = u32` and `type Feet = u32` are both `u32`, so a `Meters` passes where a `Feet` is wanted, and either is a `u32` in arithmetic. Messages say the name that was written (`cannot assign int(8) to Small`). Any type can be named: a number, a ranged integer (`type Small = u32#8`), a pointer, a slice, an array, an optional, a tuple or struct, a function type (`type Scale = (u32) -> u32`), a generic type applied (`type Bytes = Vec(u8)`, [8.5](#85-generic-types)), or a name (`type Pt = Point`). A name in parentheses is the name, as any type is ([2.7](#27-tuple-types)).

<!-- spec:begin compile -->

```ents
type Meters = u32
type Feet = u32
type Count = u32
type Small = u32#8
type Scale = (u32) -> u32

func feet(m: Meters) -> Feet => m * 3                       // a Meters is a u32, and so is a Feet
func clamp(x: u32) -> Small => if x < 8 { x } else { 7 }     // x is a u32#8 where x < 8
func twice(comptime f: Scale, x: u32) -> u32 => f(f(x))      // feet is a (u32) -> u32
func count(n: u64) -> Count => n to Count                    // a cast to the name

test "a name is the type it names" {
  assert feet(2) == 6
  assert clamp(9) == 7
  assert twice(feet, 1) == 9
  assert count(4294967297) == 1
}
```

<!-- spec:end -->

What can be done with the type written out can be done with its name:

- A name for a pointer is dereferenced, one for a slice or an array has `.ptr`, `.len` and elements, and one for an optional is unwrapped by `if let` and `??`.
- A literal is laid out for a name as for the type it names: `data list: S = [4, 5, 6]`, `let q: *A = &[1, 2, 3]`.
- A pointer to an array becomes a slice under any of their names, and the conversions of [Every Implicit Conversion](#every-implicit-conversion) apply to names as to what they name.
- A pointer to a name for an array is a pointer to that array in every use: with `type Row = [3]i32`, a `*Row` has `.len` 3, indexes, loops and converts and is ranged as a `*[3]i32` is, and with `type Grid = [2]Row` a `*Grid` is a `*[2][3]i32`, rows in place ([Nesting](#nesting)). That holds at every depth and through names of names: with `type Cube = [2][3][4]u8`, a `*Cube` is a `*[2][3][4]u8`, and `c[1][2][3]` loads the one byte, 23 bytes on.
- A name for a struct is its constructor: `Pt(1, 2)` with `type Pt = Point` ([2.8](#struct-constructors)).
- A name for an enum is that enum: `type Hue = Color` takes the same variants and patterns ([2.9](#identity)).
- A name for a number uses the conversion for its underlying type (`n as Count` or `n to Count`). `Count(n)` is no cast, and neither is `u32(n)` ([Explicit Casts](#explicit-casts)).
- A name for a ranged integer proves an index as the range does, and gives an operator its range: with `type Slot = u32#8`, `squares[i]` and `squares[i + 0]` for an `i: Slot` need no check, and `squares[i * 1000]` is `index type u32#7001 may exceed *[8]u32 bounds`.

Names for a pointer, a slice, an optional and an array, each used as what it names:

<!-- spec:begin compile -->

```ents
type P = *mut u32
type S = []u16
type O = ?*u32
type A = [3]u16
type Slot = u32#3

data cells = mut [0:u32; 4]
data shorts = [1:u16, 2, 3]
data list: S = [4, 5, 6]

func bump(p: P) -> u32 {
  p.* += 1
  return p.*
}
func last(s: S) -> u16 => s[s.len - 1] ?? 0
func read(o: O) -> u32 => if let q = o { q.* } else { 0 }
func at(i: Slot) -> u16 => shorts[i]                    // proven by the range

test "names are the types they name" {
  let p: P = &cells[0]
  assert bump(p) == 1
  let s: S = shorts
  assert last(s) == 3
  assert read(p) == 1
  assert read(none) == 0
  assert last(list) == 6
  let q: *A = &[7, 8, 9]
  assert last(q) == 9
  assert at(2) == 3
}
```

<!-- spec:end -->

### 2.12 Limits

A program has these limits. Each is checked when it is compiled, and going over is one error where it goes over:

| What | At most | Why |
|------|---------|-----|
| a type, written out in full | 65536 parts | the compiler writes types out to name and lay out values |
| a function's parameters | 1000 registers | the WebAssembly JS API's limit for a function |
| a function's results | 1000 registers | the same |
| the value of an `if`, `if let` or `??` | 1000 registers | it is the results of a wasm block |
| everything one function holds (parameters, variables, the values its code computes) | 50000 registers | the JS API's limit on a function's locals; it also keeps the body under the 7654321 bytes the API allows |
| a program's globals | 1000000 registers | the JS API's limit for a module |
| a program's imports, and the entry module's exports | 100000 each | the same |
| brackets and prefixes nested in source | 128 deep | the compiler's parser |
| operators, calls, statements and blocks nested in source | 2000 deep | the compiler walks a program on its own stack, with what is put in (below). The command line released today reaches wabt's limit first (the next row) |
| the code of one function, nested in wasm | 10000 `if`s, `block`s and `loop`s one inside another | the compiler's writer; no program is near it. The command line released today assembles with wabt and has wabt's limit instead: 7000, where a `block` or a `loop` counts 50 and an `if` 46, 30 and 28 in the condition of an `if`, a float constant 1200, any other instruction 30 |
| the bodies of inline functions and the values of `def`s put in, one inside another | 100 deep | each is written out where it is called or named, with what it calls and names in turn. The command line released today has no such limit ([#864](https://github.com/creationix/encantis/issues/864)) |
| the inline bodies and `def` values one function takes in | 10000 in all, counted through what each takes in | the same: a body that calls another twice doubles what is written out. The command line released today has no such limit ([#864](https://github.com/creationix/encantis/issues/864)) |
| an array's length, and the size of any type in memory (an array or a struct) | 4294967295 elements, 4294967295 bytes | a 32-bit memory ([2.4](#24-fixed-arrays-value-type)) |
| a program's data, with its zeros | 4294967296 bytes (4 GiB) | a 32-bit memory ([9.0](#90-data-layout)) |
| a program's data segments, and the bytes in them | 100000, and 1073741824 bytes (1 GiB) | the JS API's limits for a module's data segments and for a module |

A limit is reached, not passed, at its number: a global `[65535]u8` (65536 parts) and parameters of exactly 1000 registers are accepted. A register is a wasm value: a number, a bool or a pointer is one, a slice two, a `u128` two `i64`s, and a struct or an array held by value one for each of its fields and elements. The sections below say how each is counted.

A type has at most 65536 parts written out in full: every name replaced by what it names, and each field, element, pointer and number counted where it stands (a type that refers to itself is counted once round), with an array held by value counted once for each of its elements (below). Names let a type double at every level, `type D2 = (a: D1, b: D1)`, and the compiler writes types out to name instances and to lay out values. A type as it is declared counts each array in it once, as one behind a pointer does, so `type Page = [65536]u8` and `type Big = (a: [40000]u8, b: [40000]u8)` are no error; a value of one held in registers is (below). A type over the limit is one error where it is declared, or where the generic type that makes it is applied, or, written in place (in a signature, a cast, after a colon, as a type argument), where it is written; the types made of it say nothing more.

<!-- spec:begin compile -->

```ents
type D0 = u8
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
type D14 = (a: D13, b: D13)
type D15 = (a: D14, b: D14)
type D16 = (a: D15, b: D15)
type D17 = (a: D16, b: D16)

func f(p: *D17) -> u8 => p.a.b.a.b.a.b.a.b.a.b.a.b.a.b.a.b.a
```

```errors
type 'D16' is too large: written out in full it has more than 65536 parts
```

<!-- spec:end -->

A value held by value — a parameter, a result, a variable or a global, with each field and element of it — is laid out in registers, so there an array counts each of its elements: `[N]T` counts 1 for itself and N times what `T` counts, and `[0]T` counts `T` once, since its element type is still written out with no elements (2 parts for `[0]u8`, as for `[1]u8`); `[2][2][2]u8` is fifteen parts where it is eight bytes. What a pointer or a slice points to is in memory and counts once, whatever its length: `*[1048576]u8`, `[][4096]u8`, a name for a large array behind a pointer and `data buf = mut [0:u8; 1048576]` are each a few parts, while a global `g: [65536]u8` or a parameter `x: [65536]u8` is over the limit (a function holds its values to far less, below). The parameters and results of a function type are held by value wherever the function type is. A value over the limit is one error where its type is written, or, where none is (`let x = p.*`, `for v in rows`, `if let v = ...`), at the variable.

<!-- spec:begin compile -->

```ents
type Page = [65536]u8
data page = mut [0:u8; 65536]
data buf = mut [0:u8; 1048576]

func first(p: *Page) -> u8 => p[0]
func last(s: []u8) -> u8 => s[s.len - 1] ?? 0
func both() -> u8 => first(page) + last(buf)
func whole(x: [65536]u8) -> u8 => x[0]
```

```errors
type '[65536]u8' is too large: written out in full it has more than 65536 parts
```

<!-- spec:end -->

A function is one wasm function, and every engine takes a wasm function of at most 1000 parameters, 1000 results and 50000 locals, its parameters among them, with a body of at most 7654321 bytes (the limits the WebAssembly JS API sets). What a function holds is counted in registers, the wasm values a value is laid out in: a number, a bool or a pointer is one, a slice two, a `u128` two `i64`s, and an array held by value or a struct one for each of its elements and fields, `[N]T` N times what `T` is. So:

- The parameters of a function are at most 1000 registers, and so are its results; so are those of an imported function and of a function type wherever it is written. It is said at the parameter or the result that goes over.
- A nested function's parameters count, after its own, the registers of each variable it captures, and its results, after its own, the registers of each variable it writes ([Nested Functions](#nested-functions)). Going over is said at its name: `the parameters are 1001 registers with the variables 'g' captures, more than the 1000 a wasm function takes — pass a large value by pointer`, and `the results are 1001 registers with the variables 'h' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer`. An instance of a generic given functions that capture counts the same way the variables it takes for them, after its own parameters and results ([8.6](#86-comptime-function-parameters)), and going over is said at the call that asks for the instance: `the parameters are 1001 registers with the variables the functions given capture, more than the 1000 a wasm function takes — pass a large value by pointer, in apply(k = ask.plus)`, and `the results are N registers with the variables the functions given write, more than the 1000 a wasm function gives back — give a large value back through a pointer, in <the instance>`.
- The value an `if`, an `if let` or a `??` gives is at most 1000 registers: it is the results of a wasm block.
- A function needs at most 50000 registers in all: those of its parameters and of its variables (what a `let`, a `for` or an `if let` binds), and those of each value its code computes. Each expression counts its registers, one at least, as often as its code is written out: a fill `[x; N]` writes `x` out N times and a deferred call is written at the end of its block and at each `return`, `break` and `continue` after it. What a `let` is given is computed into its variables, which are counted once: `let x: [49998]u8 = [0; 49998]` fits. A literal is its elements, of which the constant ones are data where the literal is laid out in memory; and a place read only in part, written, or copied as bytes to another place in memory ([11.4](#114-memory-access)), is not computed: `p.*` in `p.*[3]`, `p.*.len` and `p.* = v`, both sides of `p.* = q.*`, `rect` and `rect.origin` in `rect.origin.x`. Nor is a literal of one byte that is written to memory as one `memory.fill`: `p.* = [0; 60000]` fits, and `p.* = [1:u32; 60000]` does not. Nor are the name of a function that is called, a type argument and the count of a fill. Nor is a fill of a constant number of which only the length is taken: `[0:u8; 100000].len` is one constant, and the fill is not written ([2.4](#24-fixed-arrays-value-type)); any other literal that is measured is computed, and counts. A value computes about as much code as it has registers, so this keeps the body within its limit as well. Going over is one error, at the value or variable that goes over, and none is said of a function with an error of its own. A test is a function of its own here, and so is each instance of a generic.

A literal laid out in memory is as many bytes as its type says, whatever it takes to write: `[1:u8; 4000000000]` is 4 GB. A module holds the bytes of each of its literals up to the last that is not zero, as one data segment, and a mutable cell in a literal (`mut 7`) is a segment of its own in each copy of a repeat, where zeros are none ([9.0](#90-data-layout)). A literal that is over a limit by itself is an error where it is written. All of a program's data together is counted where the program is built (`encantis compile`, `test`, `wasm`), not by `encantis check`: more than a limit is an error at the literal that goes over. What the error says is the least there can be, as equal bytes in two constant literals are there once. An array of pointers to cells is the cells and one segment more, the pointers. Below these limits the compiler can still run out: it writes the module as text, with a byte that is no printable character as three, in one string of at most 2147483647 characters, and wabt, which assembles it, has 2 GiB for the text and what it makes of it, which takes about 200 MB of such bytes. Both are errors that say so. Load larger data at run time.

<!-- spec:begin compile -->

```ents
data ones = [1:u8; 4000000000]
data rows: *[60000][70000]u8 = [[1; 70000]; 60000]
data cells: []*mut u32 = [mut 7; 100001]
data zeros = mut [0:u8; 4000000000]     // no bytes in the module
```

```errors
the module would hold at least 4000000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
the module would hold at least 4200000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
the data is at least 100002 data segments, more than the 100000 a wasm module can have
```

<!-- spec:end -->

A large value belongs in memory, behind a pointer, where a copy from one place to another, whole (`p.* = q.*`, `p.items = q.items`) or of a range (`p[..] = q[..]`), is one `memory.copy`, and a range fill `p[..] = 0` one `memory.fill`, whatever its length ([11.4](#114-memory-access), [4.8](#48-slicerange-syntax)).

<!-- spec:begin compile -->

```ents
func hold(p: *mut [4000]u8, q: *[4000]u8) { let v = q.*  p.* = v }         // q.*, v and what is stored: 4000 registers each
func copy(p: *mut [65536]u8, q: *[65536]u8) { p.* = q.* }                  // memory.copy
func move(p: *mut [65536]u8, q: *[65536]u8) { p[..] = q[..] }              // memory.copy
func clear(p: *mut [65536]u8) { p[..] = 0 }                                // memory.fill
func pick(c: bool, p: *[1000]u8, q: *[1000]u8) -> u8 => (if c { p.* } else { q.* })[0]
func first(p: *[65536]u8) -> u8 => p.*[0]                                  // one element is read
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func hold(p: *mut [60000]u8, q: *[60000]u8) { let v = q.*  p.* = v }
func clear(p: *mut [60000]u8) { p.* = [0; 60000] }                        // one memory.fill
func fill(p: *mut [60000]u32) { p.* = [1; 60000] }
func pick(c: bool, p: *[1001]u8, q: *[1001]u8) -> u8 => (if c { p.* } else { q.* })[0]
func pass(x: [1000]u8, n: u32) -> u8 => x[0]
func back() -> (a: [500]u128, b: bool) => ([0:u128; 500], false)          // a u128 is two registers
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
function 'hold' needs more than 50000 registers, the most a wasm function has (here v: [60000]u8 is 60000)
function 'fill' needs more than 50000 registers, the most a wasm function has (here u32, written out 60000 times, is 60000)
an if that gives [1001]u8 gives 1001 registers, more than the 1000 a wasm block gives back
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func f(n: u32) -> u32 {
  let big: [1000]u32 = [0; 1000]
  func g() -> u32 => big[0] + n                  // 1001 parameters
  func h() {                                     // 1001 parameters, 1001 results
    big[1] = n
    n = 1
  }
  h()
  return g()
}
```

```errors
the parameters are 1001 registers with the variables 'g' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 1001 registers with the variables 'h' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers with the variables 'h' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

<!-- spec:end -->

The modules of a program are one wasm module, which every engine takes with at most 1000000 globals, 100000 imports and 100000 exports. A global held by value is a wasm global for each of its registers; one imported from the host is an import for each, and one the entry module exports an export for each ([7.2](#72-exports)). So the globals of a program are at most 1000000 registers in all, and its imports (a function, or each register of a global) and the exports of its entry module (a function, a memory, or each register of a global) at most 100000 each. Going over is one error, at the global, the import or the export that goes over, the modules taken in the order they are checked, an imported one before the one that imports it.

<!-- spec:begin compile -->

```ents
export global a: [65535]u8 = [0; 65535]
export global b: [65535]u8 = [0; 65535]
```

```errors
the program exports more than 100000 wasm functions, globals and memories, the most a wasm module has (here b: [65535]u8 is 65535)
```

<!-- spec:end -->

Brackets, and prefixes such as `-`, `*`, `?` and `[]` before what they apply to, nest at most 128 deep: `((((x))))` is four levels, and so is `*[]?*u8`. Deeper source is one error, `nested more than 128 deep`, before it is parsed.

What needs no bracket nests too: each operand of an operator is inside it, so `a + b + c`, which is `(a + b) + c`, is three deep at `a`. An expression, a type, a statement and a block are each one deeper than the deepest thing in them (an operand, an argument, a type that is named, the length of an array type, a statement of a block, a block of an `if` or a loop), and none is more than 2000 deep: a chain of 2000 operands, `a + a + … + a`, is the longest, and one in a `return` in a function's block is two shorter, for the statement and the block. A method call `x.f()` is two, the call and the name after the dot. Deeper source is one error where it gets that deep, `nested more than 2000 deep: operators, calls, and the types and blocks in them nest 2000 deep at most`. The compiler walks a program as deep as it nests, on a stack of 64 MiB that this limit keeps it well within.

A function's code nests in wasm as its loops, `if`s and expressions nest in its source: a `while` is a `block` and a `loop`, a `for` a `block`, a `loop` and a `block`, an `if` an `if` for each branch ([11.3](#113-control-flow-instructions)), and an operator an instruction around its operands. A function's `if`s, `block`s and `loop`s are at most 10000 one inside another, as an `if` of 10000 `elif`s is; past it is one error, at the function (or the test): `function 'run' nests its code 12000 deep in wasm: its ifs, blocks and loops are at most 10000 one inside another`.

The command line released today writes the module as text and assembles it with wabt, so until the compiler that writes the binary itself replaces it ([TS-isms](design/ts-isms.md)), its limit is wabt's and lower. wabt reads nested code on a stack of its own, and code nested deeper than that holds makes it fail, or never finish. So the deepest instruction of a function counts with each one around it, as much as wabt's stack was seen to take for it at most, with a little to spare: a `block` or a `loop` 50 and an `if` 46 (30 and 28 where they are the condition of an `if`, as each `||` of a chain `a || b || c` is), a float constant written in decimals 1200 (wabt reads one with the C library's `strtod`, whose stack frame is 8 KiB) and any other instruction 30, at most 7000 in all. That is 139 `block`s or `loop`s, 151 `if`s or 233 other instructions one inside another (the innermost counted), or a mix of them: 70 `while` loops one inside another are over the limit, 60 are not, and `x == 0 || x == 1 || ...` is within it up to 248 tests as a value, 247 as the condition of an `if` and 242 as that of a `while`. Going over is one error, at the function (or the test): `function 'run' nests its code 7620 deep in wasm, more than the 7000 that wasm text tools read`. It is found where the module is written out as wasm text (`encantis compile`, `wasm`, `run` and `test`), after the `if` chains of a function too deep have been written again in the form that nests less, so `encantis check` does not say it.

The body of an inline function is put in at each call of it ([3.5](#35-inlining)), and the value of a `def` at each use of its name ([3.1](#31-definitions-def)), with the bodies and values those call and name put in in turn. So a short program can ask for far more than it writes: with `def a1 = a0 + a0`, `def a2 = a1 + a1` and so on, each value is twice the one before, and so is each body of inline functions that call the one before twice. Two limits hold that, and both are checked before anything is put in:

- Bodies and values are put in at most 100 deep, one inside another. What a function calls or names is 1 deep in it, what that calls or names 2 deep, and so on. Deeper is one error at the call or the name that goes over: `inline 'a100' is put in 101 deep here: inline bodies and def values are at most 100 one inside another; declare it without inline`, and of a `def`, `def 'a100' is put in 101 deep here: inline bodies and def values are at most 100 one inside another; write the number it comes to as its value`.
- One function takes in at most 10000 of them in all. A call of an inline function counts 1 and what its body takes in, and a use of a `def` counts 1 and what its value takes in: above, `a0` takes in nothing, `a1` 2, `a2` 6 and `a12` 8190, so `a13` is over the limit. More is one error at the call or the name that goes over: `function 'f' takes in more than 10000 inline bodies and def values, counted through what each takes in (here 'a12' is 8191 of them); declare it without inline`, and where it is a `def`, `write the number it comes to as its value`.

What takes them in is whatever the call or the name is written in: a function, a nested function, a test, the value of a global or of a `data` (`data 'table' takes in more than 10000 …`), and an inline function or a `def` itself. What is laid out in memory counts as what is held in registers does: a call or a name in a literal after `&`, in a store and in an index counts 1, and a call in the element of a fill that is laid out counts once for each element. Those two are held to the limits where they are declared, used or not, so the error is at the first that goes over, and what calls or names that one says nothing more. A deferred call counts once for each place it is written out ([Defer](#defer)): at each `return`, `break` and `continue` that leaves its block, and at the end of the block unless its last statement is one of those with no `when`. A call of an inline function in the element of a fill `[x; N]` counts `N` times, as the element's code is written out for each element: `[[g(); 100]; 100]` takes in 10000 bodies of an inline `g`. A `def` named there counts once: its value is held by the limit on registers below, which counts each expression as often as it is written out.

The 2000 levels a program nests are counted through what is put in too, since the compiler walks that as it walks the source. A value is as deep as its name, a body one deeper than its call, and what is in them is deeper by that much: a body 1000 deep called 1001 deep is `inline 'g' put in here nests 2001 deep: operators, calls, statements and blocks nest 2000 deep at most, counted through the inline bodies and def values put in; declare it without inline`. A deferred call is as deep as the way out it is written at.

The command line released today has none of these limits. It writes out what the program asks for, and one that asks for too much runs it out of time or memory ([#864](https://github.com/creationix/encantis/issues/864)).

### 2.13 Brands

`type RopeId = brand u32` declares a *brand*: a type of its own, which no other type is a value of. A `RopeId` is no `u32` and no `CellId`, though each is a `u32` in wasm, so an id of one table can't be given for another's, and a plain number can't stand in for either. Any type can be branded: a number, a ranged integer, a slice, a pointer, a struct, an enum. A brand is declared only as the body of a type, `type B = brand T`, or of a generic type ([Generic Brands](#generic-brands)), so it is always seen where it is declared. `brand` is no keyword elsewhere: it is a name like any other.

A brand costs nothing. It is checked and then gone: its wasm is its type's, and a program with brands is the bytes of the same program with each brand the type it is of.

**A value of a brand** comes from three places: a value of the brand, an untyped constant, or `as`.

- An untyped constant is a value of a brand as of the type it is of: `rope(0)`, `let r: RopeId = 3`, a `def`, a constant expression (`2 * first + 1`), and a string for a brand of `[]u8` (`let who: Name = "rope"`). So is a tuple or an array written out whose every part is one.
- A typed value, such as a `u32` variable, a value of another brand or a call's result, is made one only with `as`: `n as RopeId`, `c as RopeId`. A tuple or an array written with a typed part is made one with `as` too: `(items, 0) as Set(K)`. `to` and `asbits` don't make a brand or read one, and a brand has no constructor: `Pair(a, b)` for `type Pair = brand (a: u32, b: u32)`, and `Set(u32)(items, 0)`, are errors that say to write `(a, b) as Pair`.
- A view names its type, as `as` does, so it makes and reads brands: `view(RopeId, bytes)` reads bytes as ids, and `view(u32, ids)` ids as numbers. `ids.u32` of a slice of ids reads them as numbers naming neither, and is an error.
- A brand is read as its type only with `as`, too: `r as u32`. Nothing turns it into its type without one.

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type CellId = brand u32
type Name = brand []u8
def first = 1

func rope(id: RopeId) -> u32 => id as u32          // read as a number with as

export func f(n: u32, c: CellId, r: RopeId) -> u32 {
  let a: RopeId = 3                  // an untyped constant
  let b: RopeId = 2 * first + 1      // a constant expression
  let who: Name = "rope"             // a string, for a brand of []u8
  return rope(r) + rope(0) + rope(a) + rope(b) + rope(n as RopeId) + rope(c as RopeId) + who.len
}
```

```ents
type RopeId = brand u32
type CellId = brand u32

func rope(id: RopeId) -> u32 => id as u32

export func f(n: u32, c: CellId, r: RopeId) -> u32 {
  let a = rope(c)
  let b = rope(n)
  let k: u32 = r
  return 0
}
```

```errors
argument 1: cannot assign CellId to RopeId
argument 1: cannot assign u32 to RopeId
cannot assign RopeId to u32
```

<!-- spec:end -->

**A brand is compared, never computed with.** It compares with a value of its own brand or an untyped constant, with the comparisons of the type it is of (all six for a number, `==` and `!=` for a pointer, [4.3](#43-comparison-operators)), and the result is a `bool`. `min` and `max` compare, so they take two values of one brand of a number, or one and an untyped constant, and give the brand: `max(r, s)` of two `RopeId`s is a `RopeId` (of a brand of anything else they are refused, `max cannot be applied to Flag: it is a brand of bool, which is no number`). Nothing else applies to it: no arithmetic, no bitwise operator, no shift, no `-`, `~` or `!`, no `+=`, and no count for a loop (`for i in r`). What is computed is computed with the number and made a brand again: `(r as u32 + 1) as RopeId`. `r + 1` for a `Slot = brand u32#8` could be 8, which is no `Slot`, and that `as` is where the program says it is one. Compared with a typed value of another type, or of another brand, it is an error that says how to make one of the other. A constant it is compared with is one of the type it is of: `r == -1` and `r == 1.5` are errors for a `RopeId`.

Nor is a brand an operand of a builtin, but `min` and `max`, which compare: of values of one brand, or of one and constants, they are that brand. `clz(r)`, `popcnt(r)`, `abs(x)` and `sqrt(x)` of a brand are errors. On the right of a compound assignment it computes with nothing either: `n <<= r` and `p += r` are errors, as `n = n << r` is.

**A value of a brand is no number**, whatever its value: `4 as RopeId` is a `RopeId`, which no `u32` takes, and a `def` of it is a `RopeId` constant, which is no array length, repeat count, range bound, loop count or comptime argument.

**A brand of `bool`**, `type Flag = brand bool`, follows the same rule: it is no condition (of an `if`, a `while`, an `assert` or a `when`) and no operand of `&&`, `||` or `!`. It is compared: `g == true` tests it. `true` and `false` written where one is wanted are values of it, as constants are of a brand of a number: `let g: Flag = true`, `return false`. An `if` that gives one of them is a `bool`, which `as` makes one: `(if c { true } else { false }) as Flag`.

<!-- spec:begin compile -->

```ents
type RopeId = brand u32

func next(r: RopeId) -> RopeId => (r as u32 + 1) as RopeId

test "ids compare" {
  let r: RopeId = 3
  assert r == 3
  assert r < next(r)
  assert next(r) != r
}
```

```ents
type RopeId = brand u32
type CellId = brand u32

export func f(r: RopeId, c: CellId, n: u32) -> bool {
  let a = r + 1
  let b = r == c
  let d = r < n
  return false
}
```

```errors
'+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'==' cannot be applied to RopeId and CellId: a brand compares with its own brand or a constant
'<' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; n as RopeId makes one
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type Flag = brand bool
type Real = brand f32
def four = 4 as RopeId

export func f(n: u32, r: RopeId, x: Real, g: Flag) -> RopeId {
  let a = clz(r)
  let b = sqrt(x)
  n <<= r
  let c: u32 = four
  if g { return 0 }
  return min(r, 3)                   // min and max compare: a RopeId
}
```

```errors
clz cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number
sqrt cannot be applied to Real: a brand is compared, never computed with; x as f32 reads it as a number
'<<=' cannot be applied to u32 and RopeId
cannot assign RopeId to u32
condition must be bool, not Flag: a brand is compared, never tested; g == true tests it
```

```ents
type Flag = brand bool

func flipped(g: Flag) -> Flag {
  return false when g == true
  return true
}

test "a flag is compared" {
  let g: Flag = true
  assert flipped(g) == false
}
```

<!-- spec:end -->

A brand is in the classes `eq` and `ord` of [8.3](#83-requirements) where the type it is of is, and in none of `num`, `int` and `float`: a generic compares ids, and does no arithmetic on them. What it reads of a brand is the brand's: `larger(a, b)` of two `RopeId`s is a `RopeId`.

**What a brand holds is read as its type holds it.** A brand of a slice has its `.len`, its elements and its loop; a brand of a struct its fields; a brand of a pointer what it points to. A part of a brand of a slice keeps the brand: with `type Name = brand []u8`, `name[0..4]` is a `Name` (a `?Name` where the range is not known to fit, as any range is, [2.6](#26-slices)). It is still no `[]u8` without `as`, and a `[]u8` no `Name`.

<!-- spec:begin compile -->

```ents
type Name = brand []u8

func spaces(n: Name) -> (count: u32) {
  count = 0
  for b in n { if b == ' ' { count += 1 } }
}

test "a name is read as its bytes" {
  let who: Name = "rope walker"
  assert who.len == 11
  assert who[1] == 'o'
  let short: Name = who[..4]              // a part of a Name is a Name
  assert short.len == 4
  assert spaces(who) == 1
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type Pair = brand (a: u32, b: u32)

export func f(a: u32, bytes: []u8, ids: []RopeId) -> u32 {
  let made = view(RopeId, bytes)     // bytes read as ids: named
  let read = view(u32, ids)          // ids read as numbers: named
  let p = Pair(a, a)
  let q = (a, a) as Pair
  return made.len + read.len + ids.u8.len + q.b
}
```

```errors
Pair is a brand, which has no constructor: it is made with as, (a, a) as Pair
.u8 of []RopeId is no view: it reads RopeId as numbers, naming neither; view(u8, ids) names them
```

<!-- spec:end -->

#### Tables

A brand of `u32` is an index, and a table *claims* it: `[RopeId]T` is a table of `T` indexed by `RopeId`.

- **With `type RopeId = brand u32`, `[RopeId]T` is a slice**, `[]T` in wasm, and `[RopeId]mut T` a writable one, indexed with its length checked as any slice's is ([4.7](#47-bounds-checked-indexing)). **With `type Slot = brand u32#8`, `[Slot]T` is an array of 8**, `[8]T`, whose index is proven by its type: `squares[s]` for an `s: Slot` is a plain load. It is held behind a pointer, `*[Slot]T`, as any array is. No other type claims a table: not a brand of another integer (claim `brand u32#256` for one of 256), and not a name that is no brand.
- **A table is indexed by its brand, or by an untyped constant**, and by nothing else: `ropes[c]` for a `CellId` and `ropes[n]` for a `u32` are errors, the second saying `n as RopeId makes one`. **A brand indexes only a table that claims it**: `plain[r]` into a `[]u32` is an error that says `r as u32`. The same holds for the bounds of a range.
- **Its loop gives the brand**: `for id, x in ropes` has `id: RopeId`, so a loop over a table needs no arithmetic on ids.
- **A range of a table starts again at 0, and is a plain slice**: `ropes[2..5]` is a `[]T`, since keeping the brand would give old ids new meanings. The whole of it, `ropes[..]`, is the table.
- **A table is made, and read as its slice or array, with `as`**: `cells as [RopeId]mut u32`, `ropes as []u32`. A literal laid out for one is its elements, as for any slice or array: `data squares: *[Slot]u32 = [0, 1, 4, 9, 16, 25, 36, 49]`.
- **A pointer to an array table is no pointer to the array**: a `*[Slot]u8` is no `*[8]u8`, nor the reverse, nor a `*[Other]u8` of another brand of `u32#8`, without `as`. The address of an element, `&ropes[r]`, is indexed as reading the element is.
- **A copy of a range is of the same elements, brands and all**: `ids[..] = numbers` for `ids: []mut RopeId` and `numbers: []u32` is an error, as `numbers[..] = ids` and a copy of `CellId`s are.

A branded index says which kind of table it is for, not which table it came from: two `[RopeId]Rope` are indexed by one brand.

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type Slot = brand u32#8

data squares: *[Slot]u32 = [0, 1, 4, 9, 16, 25, 36, 49]
data cells = mut [10:u32, 20, 30]

func square(s: Slot) -> u32 => squares[s]          // proven by Slot's range
func weight(xs: [RopeId]u32) -> (sum: u32) {
  sum = 0
  for id, x in xs { sum += x * (id as u32) }       // id: RopeId
}
func clear(xs: [RopeId]mut u32, r: RopeId) {
  if let p = &xs[r] { p.* = 0 }
}

test "tables" {
  assert square(3) == 9
  let ropes = cells as [RopeId]mut u32
  assert (ropes[1] ?? 0) == 20
  assert weight(ropes) == 20 + 60
  clear(ropes, 2)
  assert weight(ropes) == 20
}
```

```ents
type RopeId = brand u32
type CellId = brand u32

export func f(ropes: [RopeId]u32, plain: []u32, c: CellId, r: RopeId, n: u32) -> u32 {
  let a = ropes[c] ?? 0
  let b = ropes[n] ?? 0
  let d = plain[r] ?? 0
  return 0
}
```

```errors
[RopeId]u32 is indexed by RopeId, not CellId
[RopeId]u32 is indexed by RopeId, not u32: n as RopeId makes one
RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type Slot = brand u32#8

func array(p: *[Slot]u8) -> *[8]u8 => p
export func f(ids: []mut RopeId, numbers: []u32, t: [RopeId]u8, i: u32) -> u8 {
  ids[..] = numbers
  if let e = &t[i] { return e.* }
  return 0
}
```

```errors
cannot assign *[Slot]u8 to *[8]u8
cannot copy []u32 into a range of RopeId
[RopeId]u8 is indexed by RopeId, not u32: i as RopeId makes one
```

<!-- spec:end -->

#### Generic Brands

A generic type's body can be a brand, `func Set(comptime K: type) -> type => brand (items: []K, n: u32)`: each application is a brand of its own, one for each list of arguments, however they are written. A struct with the same fields is no `Set(u32)` without `as`, so a set can't be made by accident from its parts, though a deliberate `as` still makes one. Its fields are read as any struct's are.

<!-- spec:begin compile -->

```ents
func Set(comptime K: type) -> type => brand (items: []K, n: u32)
func empty(comptime K: type, items: []K) -> Set(K) => (items, 0) as Set(K)
func size(comptime K: type, s: Set(K)) -> u32 => s.n

test "a set is made with as, and read as its struct" {
  let s = empty(u32, &[1, 2])
  assert size(u32, s) == 0
  assert s.items.len == 2
}
```

<!-- spec:end -->

#### Across Modules and at the Host

**A brand belongs to the module that declares it.** It is known by that module and its name there, so two modules' brands of one name and one type are two brands: where `ropes.ents` and `cells.ents` each declare `type RopeId = brand u32`, an id of one is no id of the other, and a module that declares a `RopeId` of its own has neither.

A module exports a brand with `export type RopeId = brand u32`, by its name, and another module uses it only by importing it. It is imported by its name, `import "./ropes" ("RopeId")`, or, under a name of the module's choosing, with its declaration written again, as for a function ([7.1](#71-imports)): `import "./ropes" "RopeId" type Rope = brand u32` is `ropes.ents`'s `RopeId`, called `Rope` here. A module imports a brand from the module that declares it, which every module that imports it agrees on, through any number of modules between: a module that imports `RopeId` and exports `func shelve(id: RopeId) -> RopeId` gives and takes `ropes.ents`'s ids. A module exports only the brands it declares.

<!-- spec:begin compile -->

```ents
// ropes.ents
export type RopeId = brand u32

export func new_rope() -> RopeId => 7
export func length(id: RopeId) -> u32 => id as u32
```

```ents
// main.ents
import "./ropes" (
  "RopeId" type Rope = brand u32
  "new_rope" "length"
)

export func f() -> u32 {
  let r: Rope = new_rope()
  return length(r) + length(2)
}
```

<!-- spec:end -->

When the program is checked, what an import writes is compared with the export, as it is for a function:

| Mistake | Error |
|---|---|
| Another type under the brand | `import 'RopeId' of './ropes' writes type RopeId = brand u64, but the module exports a brand of u32` |
| A name that is no brand | `'length' in './ropes' is not a brand` |
| The brand written as the type it is of | `import 'RopeId' of './ropes' writes type Plain = u32, but the module exports a brand of u32` |
| A brand of a host import | `a brand is imported from a source module, and 'env' is the host's: the host knows no brand` |
| An import of a function that writes the module's own `RopeId` for another module's | `import 'new_rope' of './ropes' writes func() -> RopeId, but the module exports func() -> RopeId: the RopeId written here is main.ents's, and the one it exports is ropes.ents's. A brand is its module's own, and another module uses it by importing it, as in "RopeId" type RopeId = brand u32` |

A message that would read two brands alike names each as the module knows it, with the module whose it is, and its name there where that is another: with `ropes.ents`'s `RopeId` imported as `Rope`, and a `RopeId` of the module's own, `length(x)` for `x: RopeId` is `argument 1: cannot assign RopeId (ok.ents's) to Rope (ropes.ents's RopeId)`. A brand inside a type is said after it: `cannot assign *RopeId to *RopeId: the RopeId here is ok.ents's, and the one wanted is Rope (ropes.ents's RopeId)`.

A type that is no brand is imported the same way ([7.1](#types-of-another-file)), but it is the type it names: a module that writes the same type itself has it too. A test block imports no type; the module imports it, for its tests too. A generic brand is imported as any generic type is, `"Id" func Id(comptime T: type) -> type` ([8.5](#85-generic-types)), and its applications are the declaring module's, whichever module applies it.

The host sees the type a brand is of: an exported `func rope_len(id: RopeId) -> u32` takes an `i32`. Nothing checks that what the host gives is one, but for the range of a brand of a ranged type, which is checked as any range is ([7.2](#72-exports)). `encantis lib`'s FFI header names each brand of the program once, `typedef uint32_t lib_RopeId;`, by its name in the module that declares it, whatever an importer calls it, so the intent reaches C, and uses the name for its parameters and results. Brands of one name of several modules are each named with their module's file too: `lib_ropes_RopeId`, `lib_cells_RopeId`.

<!-- spec:begin compile -->

```ents
type RopeId = brand u32

export func rope_len(id: RopeId) -> u32 => id as u32 + 1
```

```ents same-wasm
type RopeId = u32

export func rope_len(id: RopeId) -> u32 => id as u32 + 1
```

<!-- spec:end -->

## 3. Declarations

A module is a list of declarations. This chapter covers those that name a value or code: `def` (a constant), `data` (bytes laid out in memory), `let` and `global` (variables) and `func` (functions). A type is declared with `type` ([2.11](#211-type-names)) or `enum` ([2.9](#29-enum-types-algebraic-data-types)); `import`, `export` and `memory` are in [7. Modules](#7-modules); a `test` block holds code that checks the module, run by `encantis test` ([Tests](#12-tests)).

Where each declaration can stand:

| Where | What it holds |
|---|---|
| The module | every declaration: `func`, `def`, `data`, `global`, `type`, `enum`, `import`, `export`, `memory`, `test` |
| A `test` block | `def`, `data`, `func`, `import`, nested `test` blocks, and statements |
| A function body | statements only: `let`, assignments, loops, `return` and the rest of [5. Statements & Control Flow](#5-statements--control-flow), and expressions, and functions (a nested function, [Nested Functions](#nested-functions)) |

Anything else is a syntax error at its keyword: a `def`, `data`, `global` or `type` in a function body, a `global`, `type`, `enum`, `memory` or `export` in a test. `export` before a `func` in a body is a syntax error too (`export is written at module level: a function declared in a body cannot be exported`).

**Order.** The declarations of a module can stand in any order. A function body sees every name of the module, declared above it or below it, and a type sees every type and `def` of the module wherever they are declared (`type Row = [n]u8` can come before `def n = 4`). A test sees the module as a function body does, in the `def`s and the `data` it declares too ([12.4](#124-declarations-in-a-test)). A value worked out when the program is compiled sees only what is declared above it: the value of a `def`, the values of a `data` block and the initializer of a `global` can name the defs and the data declared before them, and a name declared further down is `unknown identifier`, followed by the declaration's own error: `def value must be a compile-time constant`, `global initializer must be a compile-time constant`, or `data 'xs' is laid out at compile time: its values must be constants`.

<!-- spec:begin compile -->

```ents
export func area() -> u32 => side * side     // side is declared below: a body sees it

def side = 6
def half = side / 2                           // side is declared above
global start: u32 = half                      // so is half

test "a body sees the whole module" {
  assert area() == 36
  assert start == 3
}
```

```ents
global limit: i32 = step * 4
def step = 2
```

```errors
unknown identifier 'step'
```

<!-- spec:end -->

**Names.** A name declared at the level of the module belongs to one declaration: a second one of the same name is an error (`'size' is already declared`), also for two functions ([One Function per Name](#one-function-per-name)). A variable, whether of a `let`, a loop or an `if let`, can take a function's name, which it hides where it is seen, and no other name the module declares ([3.3](#33-variables), [Loop Variables](#loop-variables)). A parameter can take the name of a global, a function, an import or a `data` block, which it hides in the body, but not a `def`'s ([3.4](#34-functions)). A nested function's name is its own where it is seen: it takes no name of the module, of a variable or of another nested function seen there, and no other name of the function that declares it is the same ([Nested Functions](#nested-functions)).

**Unused declarations.** The compiler warns `'x' is never used` for a function, `def`, `data` block, `global` or import of the module that nothing uses and that is not exported. What only a test uses is used, also in a build that leaves the tests out (`encantis compile`, `wasm`, `lib`). An unused type, parameter or local variable gets no warning. A warning never stops a build; the command line prints it to standard error ([Tools](#tools)). A nested function that its function neither calls nor gives gets the same warning ([Nested Functions](#nested-functions)).

<!-- spec:begin compile -->

```ents
def limit = 10
def spare = 20
data name = "hits"
global hits: u32 = 0

func twice(x: u32) -> u32 => x * 2      // only the test calls it, and that is a use
func old() { hits = 0 }

export func hit(n: u32) {
  func add() { hits += n }
  func undo() { hits -= n }             // nested, and nothing calls it
  if n < limit { add() }
}

test "a name is used where a test uses it" {
  hit(3)
  assert hits == 3 && twice(hits) == 6
  assert name.len == 4
}
```

```warnings
'spare' is never used
'old' is never used
'undo' is never used
```

<!-- spec:end -->

### 3.1 Definitions (`def`)

`def name = value` names a compile-time constant. Each use of the name is the value, as if it were written there in parentheses: a `def` takes no memory, has no address and is no wasm global, and each use compiles as the value written there would. `def mask = 0xff:u32` is `(i32.const 255)` wherever it is used, and `def page = 64 * 1024` used as a `u64` is `(i64.mul (i64.const 64) (i64.const 1024))`, which an optimizer such as `wasm-opt` folds.

The value is one scalar: an integer, a float, `true` or `false`, a codepoint (`'a'`), or an expression of these and of other defs with `+ - * / %`, `& | ^`, the shifts `<<` and `>>`, unary `-` and `~`, `abs`, `min` and `max` of these (`def top = max(3, 7)`), `sizeof(T)`, and the `.len` of `data` or of a range of it with constant bounds (`table[1..3].len`). A rotate, a comparison, `&&`, `||`, `!`, an `if`, any other call (of a builtin too), an integer division by zero, a global and a variable are not constants (`def value must be a compile-time constant`). An enum's variant is no scalar: `def c = Red` is `def value must be a number or a bool: Red is a value of the enum Color; use a global` ([2.9](#29-enum-types-algebraic-data-types)). A literal divisor that can be zero is an error. An address is no number the program is compiled with, so none is a `def`'s value ([Addresses in Static Storage](#addresses-in-static-storage)): `def d = table` and `def at = table as u32` are the same error. A value refused for the type written on it, or that it is cast to, has that one error: `def c = Red:u32` is `cannot assign Color to u32`. A `def` is a name and a value, and no type is written on the name: `def buf: [4096]u8` is a syntax error. A type is given on the value, `def mask = 0xff:u32`.

The value is found where the `def` is declared, so the names in it mean what they mean there: after `def rows = table.len`, `rows` is the length of the module's `table` also in a function with a parameter `table`. What a `def` names or measures is not part of a use, which is the number: `rows` compiles as `8:u32` does, and the string of `def digits = "0123".len` is laid out nowhere.

<!-- spec:begin compile -->

```ents
type Row = [width]u8                    // data a type measures can be declared below it

data table = [10:u8, 20, 30, 40]
def width = table[1..].len
def digits = "0123".len

func rows(table: []u8) -> u32 => width * 100 + table.len

test "a def keeps the value it has where it is declared" {
  assert rows("ab") == 302
  assert sizeof(Row) == 3 && digits == 4
}
```

```ents
data table = [10:u8, 20]
def first = table
def at = table as u32
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
```

<!-- spec:end -->

With no type written, a `def` is the constant its value is. It is untyped when its value is (literals, operators on these): each use takes the type that use wants, as the literal itself would, and where nothing says, the literal's default type ([Integer Literals](#integer-literals)). Each use is checked on its own, so a `def page = 64 * 1024` can be a `u64` in one place and an `i32` in another, and used as a `u16` it is `cannot assign int(65536) to u16`. With a typed value, `def mask = 0xff:u32`, `def s = sizeof(Pt)` or `def n = buf.len` (each a `u32`, [10.4](#104-sizes)), it is of that type at every use, and widens from there as any `u32` does: `s` used as a `u8` is `cannot assign u32 to u8`.

A use is taken or refused as the value written there would be, also where the value names something or calls a builtin: with `def third = abs(1.0) / 3.0`, `third` is an `f64` as it stands, and as an `f32` it is `not exactly representable`, as `1.0 / 3.0` is ([Integer Literals](#integer-literals)). An infinity, a NaN and a negative zero are kept as they are.

<!-- spec:begin compile -->

```ents
def page = 64 * 1024        // untyped: the type of each use
def mask = 0xff:u32        // typed: a u32 at every use
def slots = 8
def newline = '\n'
def inf = 1.0e308 * 2.0

data cells = mut [0:u32; slots]

func pages(bytes: u64) -> u64 => (bytes + page - 1) / page
func fraction(bytes: f64) -> f64 => bytes / (page to f64)
func low(x: u32) -> u32 => x & mask
func is_newline(c: u8) -> bool => c == newline

def big = max(3.0e38:f32, 0.0) * 10.0
def third = abs(1.0) / 3.0

test "a def is its value at each use" {
  let f: f32 = big
  assert f > 3.0e38 && third * 3.0 == 1.0
  assert pages(100000) == 2
  assert fraction(32768.0) == 0.5
  assert low(0x1234) == 0x34
  assert is_newline(10)
  assert cells.len == slots
  assert inf > 1.0e308
}
```

<!-- spec:end -->

A typed `def` laid out in memory is its value in its type, then widened: `def tenth = 0.1:f32` in an `f64` of `data` is the `f32` nearest 0.1, widened, as it is in code, not the `f64` nearest 0.1. So is `-tenth`, so is a literal typed `f32` (`0.1:f32`, `(0.1:f32):f64`), so is an `f64` def whose value is one (`def wide = tenth:f64`), and so is data that is the one number (`data one: *f64 = tenth`). Each `data` of a number is a block of its own type, also where two of them are one def's value. An `f32` constant is the `f32` nearest the number written, ties to even, in code and in data alike: 1.0000000596046448 is just past halfway between 1 and the next `f32`, so it is the next, though the `f64` nearest it is that halfway point. Cast, the number is that `f64`, which the cast rounds as at run time: `1.0000000596046448 to f32` is 1, in a global and in data as in code. Negating a float zero (`def z = 0.0:f32`) gives negative zero. With `def k = 0`, `-k` is integer zero and `(-k) to f64` gives positive zero.

<!-- spec:begin compile -->

```ents
def tenth = 0.1:f32
def wide = tenth:f64
def k = 2.5:f32
def z = 0.0:f32
def inf = 3.5e38 to f32
def m = 1.0e308 * 2.0

type Single = f32
def zs = 0.0:Single

data wides: *[4]f64 = [tenth, -tenth, 0.1:f32, wide]
data one: *f64 = tenth
data small: *f32 = k
data large: *f64 = k
data zeros: *[1]f32 = [-z]
data nz: *f32 = -z
data nzs: *Single = -zs
def nought = 0
data nought_neg: *[1]f64 = [(-nought) to f64]
data tie: *[1]f32 = [1.000000059604644775390625]   // halfway between 1 and the next f32
data past: *[1]f32 = [1.0000000596046448]          // just past it
global cast: f32 = 1.0000000596046448 to f32       // the f64 it is read as, rounded
data casts: *[1]f32 = [1.0000000596046448 to f32]

func widened() -> f64 => tenth
func tied() -> f32 => 1.000000059604644775390625
func passed() -> f32 => 1.0000000596046448
func casted() -> f32 => 1.0000000596046448 to f32

test "an f32 def widens from its own type, in data as in code" {
  assert wides[0] == widened()
  assert wides[1] == -widened()
  assert wides[2] == widened()
  assert wides[3] == widened()
  assert one.* == widened()
  assert wides[0] != 0.1
  assert small.* == 2.5
  assert large.* == 2.5
  assert zeros.u32[0] == 0x80000000
  assert inf > 1000000.0
  assert tie[0] == tied()
  assert tied() == 1.0
  assert nz.u32[0] == 0x80000000
  assert nzs.u32[0] == 0x80000000
  assert nought_neg.u64[0] == 0
  let back: f64 = (-nought) to f64
  assert 1.0 / back > 0.0
  assert m > 1000000.0
  assert past[0] == passed()
  assert passed() == 1.00000011920928955078125
  assert cast == casted()
  assert casts[0] == casted()
  assert casted() == 1.0
}
```

<!-- spec:end -->

The decimal leaf `16777217.1:f32` rounds once to `f32`. Code and data widen that same value to `f64`, including in a repeated element or a row of an array.

<!-- spec:begin compile -->

```ents
data flat: *[1]f64 = [16777217.1:f32]
data rep: *[2]f64 = [16777217.1:f32; 2]
data table: *[1][2]f64 = [[16777217.1:f32, 0.0]]

func code() -> f64 => 16777217.1:f32

test "a float constant rounds once, in data as in code" {
  assert code() == 16777218.0
  assert flat[0] == code()
  assert rep[0] == code()
  assert table[0][0] == code()
}
```

<!-- spec:end -->

A `def` names a number, never something laid out in memory: an array, a string or a tuple is not a `def`'s value. A table of values is `data` ([3.2](#32-data-declarations-data)), and a pair is two defs. A typed `def` whose value does not fit its type is refused where it is declared, whether it is used or not. Each of these is one error, at the def, and its uses say nothing more:

<!-- spec:begin compile -->

```ents
def origin = (0.0, 0.0)
def primes = [2, 3, 5, 7]
def byte = 300:u8
def small = 300

func f() -> u8 => small
func g() -> u8 => byte
```

```errors
def cannot hold a tuple: a def is one number or bool — write a def for each part
def cannot contain array/string literals — use 'data primes = ...' instead
cannot assign int(300) to u8
cannot assign int(300) to u8
```

<!-- spec:end -->

A value in parentheses is the value inside, so `def k = (1 + 2)` is 3. A numeric cast of a constant is a constant ([Explicit Casts](#explicit-casts)): `def low = 300 as u8` is a `u8`, 44.

A function body sees the defs declared below it as well as those above ([3](#3-declarations)), and a use of a def is its value wherever the body stands: one above the declaration compiles as one below it does, to the value written there.

<!-- spec:begin compile -->

```ents
def k = (1 + 2)
def low = 300 as u8

func take(c: f32) -> f32 => c
func above() -> f32 => take(near)               // near is declared below
def near = 1.0000000596046448                   // just past halfway between 1 and the next f32
func below() -> f32 => take(near)

test "a def is its value, above its declaration too" {
  assert k == 3
  assert low == 44
  assert above() == below()
  assert above() == 1.00000011920928955078125   // the f32 nearest the literal
}
```

<!-- spec:end -->

So does a test, in its statements and in what it declares, and a type, where a sign before the name of a def of a written number is the number's, as it is below the def: `-tenth` is -0.1, which an `f32` rounds. The name of a def of a codepoint is the number, and no quote written there: it fills a `*u8`, where `'a'` is refused as no string ([Codepoint Literals](#codepoint-literals)).

<!-- spec:begin compile -->

```ents
type Row = [(1.0:f32 * -tenth + 4.0:f32) to u32]u8   // -0.1 as an f32

test "a test and a type see the defs below them" {
  data cell = mut size
  data initial: *u8 = letter
  def twice = size * 2
  cell.* += 1
  assert cell.* == 5 && twice == 8 && initial.* == 97 && sizeof(Row) == 3
}

def size = 4
def tenth = 0.1
def letter = 'a'
```

<!-- spec:end -->

A `def` can stand wherever a constant can: in an expression, as the length in a type (`[n]u8`), the bound of a ranged integer (`u32#n`), the count of a repeat literal (`[0; n]`) or of a loop (`for i in n`), a comptime value argument ([8.7](#87-comptime-value-parameters)), a global's initializer and the values of `data`.

A `def` is no variable: assigning it is an error (`cannot assign to 'k': it is not a variable`, [4.5](#45-assignment-and-compound-assignment)). A `let`, a loop variable, an `if let` binding or a parameter cannot take a def's name (`'k' is already declared in this scope`, `'k' is already declared: a loop variable cannot reuse the name of a def`, `'k' is already declared: a parameter cannot reuse the name of a def`, [3.4](#34-functions)).

A `def` declared in a `test` block is that test's: it replaces the name inside that test only, and the rest of the module reads the name as if the test were not there.

Each place the name is written is a use of the def, also where its value is an expression (`def next = 'a' + 1`): the editor shows the def there and goes from there to it, its references are those places, and a def used nowhere is reported as never used.

### 3.2 Data Declarations (`data`)

`data name = literal` lays the literal out in the module's memory and binds the name to its address. The bytes are a wasm data segment: they are in memory when the module starts, and no code fills them in. The name is a constant pointer, and a use of it compiles to `i32.const` of the address. A module that has data has a memory ([7.3](#73-memory-declarations)).

| Value | The name is |
|---|---|
| an array literal, `[1:u64, 2, 3]` | `*[3]u64` |
| a repeat literal, `[0:u8; 1024]` | `*[1024]u8` |
| a string, `"hello"`, `x"9d61b19d"` | `*[5]u8`, `*[4]u8` |
| an array of tuples, `[(0, 0), (4, 3)]` | `*[2](i32, i32)` |
| a tuple, `(0.0, 0.0)` | `*(f64, f64)` |
| a number, `5`, `5:u8` or `5 to f64` | `*i32`, `*u8`, `*f64` |
| any of these written `mut` | the same pointer, `*mut` |

An untyped number takes its default type, as in a `let` ([Integer Literals](#integer-literals)). The array pointer `*[N]T` keeps the length in its type, so `.len` is a constant, and it converts to `[]T` or `[*]T` wherever one of those is wanted ([9.5](#95-array-type-conversions)): the form without a type is the usual one.

<!-- spec:begin compile -->

```ents
def count = 7:i32
data converted: *f64 = count to f64
data whole = 3.5 to i32

test "a cast of a number is laid out in its new type" {
  assert converted.* == 7.0
  assert whole.* == 3
}
```

```ents
data zeros = [0:u8; 1024]           // *[1024]u8
data key = x"9d61b19deffd5a60"      // *[8]u8
data table = [1:u64, 2, 3, 4]       // *[4]u64
data msg = "hello"                  // *[5]u8
data origin = (0.0, 0.0)            // *(f64, f64)
data corners = [(0, 0), (4, 3)]     // *[2](i32, i32)

func sum(xs: []u64) -> (total: u64) {
  total = 0
  for x in xs {
    total += x
  }
}

test "data is a pointer to its bytes" {
  assert zeros.len == 1024
  assert key[0] == 0x9d
  assert sum(table) == 10
  assert msg.len == 5
  assert origin.1 == 0.0
  assert corners[1].0 == 4
}
```

<!-- spec:end -->

**Placed data.** `data name @ address = literal` lays the literal out at that address instead of where the compiler would, with or without a type: `data screen @ 0x10000 = mut [0:u8; 4096]`, `data regs: *mut u32 @ 4 = mut 0:u32`. The address is a constant expression, as a value in data is (below), and the compiler checks, in 64-bit arithmetic, that the entry fits in the 4 GiB of a memory (`cannot place d at 4294967294: its 4 bytes do not fit in a 4 GiB memory`), that the address is a multiple of the alignment of what is laid out (a number's own size, a pointer's or a slice's 4, a struct's or an array's widest part: `cannot place a at 3: a u32 is aligned to 4 bytes`), and that no other placed entry overlaps it, in this module or in another source module of the program, all of which share one memory (`cannot place c at 516: it overlaps b, at 512 to 520`, and `…, in lib.ents` for another module's). Data the compiler places goes around placed data. The highest placed byte sets the least memory the module asks for ([7.3](#73-memory-declarations)), and an entry of zeros costs no bytes in the module, as any zeros do ([9.0](#90-data-layout)). Address 0 is null, the none of a `?*T`, and holds no data: `data x @ 0 = 7:u32` is `cannot place x at 0: address 0 is null, the none of a ?*T, and holds no data`; data may start at any address above it. The name of data is never none, so its type is no optional pointer: `data x: ?*u8 = 7:u8` is ``data is never none: write `*u8` ``.

<!-- spec:begin compile -->

```ents
data screen @ 0x10000 = mut [0:u8; 64]
data low: *mut u32 @ 4 = mut 7:u32
data words @ 0x200 = [1:u32, 2]

test "placed data is where it is placed" {
  assert (screen as u32) == 0x10000
  assert (low as u32) == 4 && low.* == 7
  assert (words as u32) == 0x200 && words[1] == 2
}
```

```ents
data a @ 3 = [1:u32]
data b @ 0x200 = [1:u32, 2]
data c @ 0x204 = [5:u8]
data d @ 0xFFFFFFFE = [1:u32]
data z @ 0 = 7:u32
export func g() -> u32 => a[0] + b[0] + c[0] + d[0] + z.*
```

```errors
cannot place a at 3: a u32 is aligned to 4 bytes
cannot place c at 516: it overlaps b, at 512 to 520
cannot place d at 4294967294: its 4 bytes do not fit in a 4 GiB memory
cannot place z at 0: address 0 is null, the none of a ?*T, and holds no data
```

<!-- spec:end -->

**A type written for data** is the type of the name, as it is for a `let` or a `global`: a pointer or a slice to what is laid out. `data cells: *[3]i32 = [1, 2, 3]` is a `*[3]i32`, `data view: []u8 = "hello"` a slice, whose type does not hold the length, `data name: *[!]u8 = "hi"` a terminated array ([2.5](#25-pointer-types)), `data stats: *mut Tally = mut (0, 0)` a `*mut Tally` and `data limit: *u32 = 100` a `*u32`. What is laid out is checked against what the pointer points to, as any value is ([2.10](#210-type-conversions)): `data d: *u32 = 1.5`, `data b: *u8 = 300:u32` and `data t: *u32 = (1, 2)` are errors, and so are the first two and the third as elements of an array (`data a: *[2]u32 = [(1, 2), 7]`, in parentheses too: `[((1, 2)), 7]`). A `*mut` or a `[]mut` needs a `mut` literal ([Mutability](#mutability)).

Any other type, the type of the value laid out, is an error that shows the pointer to write: `data stats: Tally = mut (0, 0)` is ``the type written on data is the name's, a pointer to what is laid out: write `*mut Tally` ``, and `data c: [3]i32 = [1, 2, 3]` is the same error with `*[3]i32`. The name is that pointer all the same, so its uses say nothing more. A type written on the value as well has to convert to the declared one, which is the name's: with `data a: []u8 = [7]:*[1]u8`, `a` is a `[]u8`, and giving it for a `*[1]u8` is `cannot assign []u8 to *[1]u8`.

<!-- spec:begin compile -->

```ents
type Tally = (count: u32, total: u64)

data stats: *mut Tally = mut (0, 0)   // *mut Tally
data limit: *u32 = 100                // *u32
data primes: *[4]u16 = [2, 3, 5, 7]   // *[4]u16
data name: []u8 = "encantis"          // []u8

func add(x: u32) {
  stats.count += 1
  stats.total += x
}

test "the type written is the name's" {
  add(30)
  add(12)
  assert stats.count == 2
  assert stats.total == 42
  assert limit.* == 100
  assert primes[3] == 7
  assert name.len == 8
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Tally = (count: u32, total: u64)
def wide = 0.1:f64

data d: *u32 = 1.5
data b: *u8 = 300:u32
data c: *f32 = wide
data t: *u32 = (1, 2)
data a: *[2]u32 = [(1, 2), 7]
data g: *[2]u32 = [((1, 2)), 7]
data stats: Tally = mut (0, 0)
data cells: [3]i32 = [1, 2, 3]
data p: *mut Tally = (0, 0)
```

```errors
cannot assign float(1.5) to u32
cannot assign u32 to u8
cannot assign f64 to f32
cannot assign (int(1), int(2)) to u32
cannot assign (int(1), int(2)) to u32
cannot assign (int(1), int(2)) to u32
the type written on data is the name's, a pointer to what is laid out: write `*mut Tally`
the type written on data is the name's, a pointer to what is laid out: write `*[3]i32`
a literal is constant: write `mut (0, 0)` for a *mut Tally
```

<!-- spec:end -->

An element can be a struct. A tuple gives its fields by position, or by name where it names them, as anywhere a tuple becomes a struct ([2.8](#struct-constructors)); so does a constructor. A constructor is the whole value of a `data` as a tuple literal is ([Struct Constructors](#struct-constructors)), and names its type: `data origin = Point(1, 2)` is a `*Point`, `data spot = mut Point(1, 2)` a `*mut Point`. With no type written the value is a literal: `data a = origin()` is an error (`data value must be a literal (array, string, tuple, or scalar)`), and the name is declared all the same, so its uses say nothing more. A slice field written as a string or an array literal points at that literal, which is laid out on its own, with the data it is in.

Data is laid out when the program is compiled, so each value in it is known by then: a literal, a constant expression (`1 + 1`, `k * 2` with `def k = 4`, `sizeof(u64)`), or the name of other data declared before it, which is that data's address (for a slice field, its address and length), and what is worked out from that address (`&ones[1]`, `ones[..2]`, [Addresses in Static Storage](#addresses-in-static-storage)). Anything else is an error, `data 'xs' is laid out at compile time: its values must be constants`.

With a pointer to one value written, the value is laid out as the one element of an array is, and is any value an element takes. A `*[]u8` points to a cell that holds a slice, 8 bytes, and the slice's elements are laid out apart: from a string, an array literal, the address of one, or other data. So is the cell of an `&` given for a `*[]u8`. (A `*mut` needs a `mut` literal all the same.)

An array literal inside an array literal is one element, and fits only where the element is an array, a slice or a pointer to an array: it is no number, struct or variant, and not what a pointer to one of them points to, and its elements are never spread among the outer array's. Only a string is, among one-byte numbers, where it is its bytes ([2.5](#25-pointer-types)). The same holds where a type is written on an element (`["ab":*[2]u8; 2]` is no `*[2][2]u32`, as `["ab"; 2]` is none), in a repeat, and behind an `&` in a function.

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

data points: []Point = [(1, 2), (3, 4)]
data pairs: [][2]Point = [[(1, 2), (3, 4)]]
data bytes: []u8 = [1, 2, 3, "ab"]
data each: []*Point = [&(1, 2)]

test "an array is one element" {
  assert points.len == 2 && pairs.len == 1 && bytes.len == 5 && each.len == 1
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

data a: *[2]Point = [[(1, 2), (3, 4)]]
data b: []u8 = [[1, 2], "ab"]
data c: []*Point = [[(1, 2)]]
data d: []Point = [&(1, 2)]
data e: *[2][2]u32 = ["ab":*[2]u8; 2]
```

```errors
cannot assign [2](int(1|3), int(2|4)) to Point
cannot assign [2]int(1|2) to u8
cannot assign [1](int(1), int(2)) to *Point
cannot assign *(int(1), int(2)) to Point
cannot assign a string of 2 bytes to [2]u32
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
enum Color { Red, Grey(b: u8) }
def k = 4

data name: *[]u8 = "Oslo"        // a cell that holds the string's address and length
data row: *[]u8 = [1, 2, 3]      // so does &[1, 2, 3]
data part: *[]u8 = "Oslo"[1..]
data none_yet: *?[]u8 = none
data deep: **[]u8 = &"Rome"      // the address of a cell that holds a slice
data wide: *u32 = k * 2
data spot: *Color = Grey(7)

test "a cell holds one value" {
  assert name.*.len == 4 && part.*.len == 3
  assert (row.*[2] ?? 0) == 3
  assert deep.*.*.len == 4
  assert wide.* == 8
  assert if let Grey(b) = spot.* { b == 7 } else { false }
  let local: *[]u8 = &[8, 9]
  assert (local.*[1] ?? 0) == 9
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)
type City = (name: []u8, at: Point)
type Ref = (p: *[3]i32, n: u32)

def k = 4

data cities: *[2]City = [("Oslo", (3, 4)), City(at: Point(y: 2, x: 1), name: "Rome")]
data ones = [1:i32, 1, 1]
data xs: *[4]u32 = [1 + 1, k * 2, sizeof(u64), 0xFFFFFFFF]   // 2, 8, 8, 4294967295
data refs: *[1]Ref = [(ones, 3)]                     // the address of ones, and 3

test "data values are constants" {
  assert cities[0].name.len == 4
  assert cities[1].at.x == 1
  assert xs[3] == 0xFFFFFFFF
  assert refs[0].p[2] == 1
  assert refs[0].n == 3
}
```

```ents
func two() -> u32 => 2
data xs = [1, two()]
```

```errors
data 'xs' is laid out at compile time: its values must be constants
```

<!-- spec:end -->

The blocks are laid out one after another from address 8 up, each starting at a multiple of its type's alignment, up to 8 bytes, with no padding inside them but an `extern` struct's ([9.6](#96-structs-and-slices-in-memory)). Where data lies in memory, and how equal constant literals share their bytes, is in [9.0](#90-data-layout).

A `data` block declared in a `test` block is that test's, as a `def` there is. The name is no variable: assigning it is an error (`cannot assign to 'buf': it is not a variable`); what it points to is written through it, when it is `mut`.

#### Mutability

Data is const unless its literal is `mut`, and a mutable type needs a `mut` literal ([The `mut` Keyword on Literals](#the-mut-keyword-on-literals)). `data` is the only declaration of a writable cell: `mut` before a literal anywhere else is an error. A static buffer is `data` with a `mut` literal, `data buf = mut [0:u8; 4096]`, a `*mut [4096]u8` of zeros. Const data may share its bytes with other const data and with constant literals elsewhere in the program that are equal to it; mutable data is its own:

<!-- spec:begin compile -->

```ents
def slots = 16

data table = [1:u8, 2, 3]           // *[3]u8: may share its bytes
data again = [1:u8, 2, 3]           // equal: may be the same bytes
data buffer = mut [0:u8; slots]     // *mut [16]u8: its own bytes
data counts: []mut u32 = mut [0, 0] // []mut u32: its own

func bump(i: u32#slots) -> u8 {
  buffer[i] += 1
  return buffer[i]
}

test "mutable data is written through its name" {
  assert table[2] == again[2]
  assert bump(3) == 1
  assert bump(3) == 2
  if let c = &counts[1] {
    c.* = 9
  }
  assert counts[1] == 9
}
```

```ents
data sums: []mut u32 = [0, 0]
```

```errors
a literal is constant: write `mut [0, 0]` for a []mut u32
```

<!-- spec:end -->

### 3.3 Variables

A `let` declares a variable of a function; a `global` declares a variable of the module. A variable holds a value: it lives in wasm locals or globals, one for each wasm value of its type (a struct one for each field, a slice its pointer and its length), never in memory.

| Form | Declares |
|---|---|
| `let x: T` | `x` of type `T`, still awaiting a value |
| `let x: T = v` | `x` of type `T`, set to `v` |
| `let x = v` | `x` of the type of `v`, a constant's being its default (below) |
| `let (a, b) = v` | one variable for each element of a tuple or a function's results, by position |
| `let (x:, y: py) = v` | by field name: `x` and `py` hold the fields `x` and `y`; any of the fields, in any order ([6.1](#61-pattern-forms)) |
| `let (a, (b, c)) = v` | nested, by position |
| `let (a, b): (u32, u32) = v` | with a type for the whole |
| `(a, b) = v`, `(x:, y:) = v` | without `let`: assigns variables that exist, with the same patterns ([4.5](#assigning-several-variables)) |
| `global x: T = v`, `global x = v` | a variable of the module |

**Every local has a type at its declaration and a value before its first read.** Write the type, give a value from which the compiler can infer it, or do both. With just the type, each path that reaches a read must first assign the variable. This is checked at compile time, and a variable that may be unassigned is said once, at its first such read: the later reads are the same mistake. A declaration without a value declares one name: `let (p, q): (u32, u32)` is `a declaration without a value needs one variable name`; declare each, `let p: u32` and `let q: u32`. There is no default value, run-time flag or extra storage. A global is read by any function, in an order the compiler doesn't know, so it takes a value, except where no value of its type can be written without an address ([Globals with No Value](#globals-with-no-value)).

A pattern by position has a part for each element of the value, `_` for one it does not bind ([6.4](#64-let-destructuring)): `let (a, _, c) = (1, 2, 3)`; more parts than elements is an error (`tuple has 2 fields, but pattern has 3`), and so are fewer (`let (a, b) = (1, 2, 3)` is `tuple has 3 fields, but pattern has 2`). A named part binds a plain name, not a pattern. Several names are written in parentheses: `let a, b = v` is a syntax error, `a let takes several names in parentheses: let (a, b) = v`. A variable a `let` declares can be assigned, and there is no `let mut`: `let mut x = 0` is a syntax error, `there is no 'let mut': every let can be assigned; remove 'mut'`, and so is `mut` before a name in a pattern or a parameter list (`there is no 'mut' before a name: every variable can be assigned; remove 'mut'`). A loop's variable is read-only, and `for mut i in n` is `a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it` ([Loop Variables](#loop-variables)). A global binds one name. **Not implemented:** destructuring a global, `global (lo, hi) = (1:u32, 2:u32)`: it is refused (`global destructuring is not supported yet`). Declare a global for each part.

<!-- spec:begin compile -->

```ents
func count(n: u32) -> u32 {
  let mut total: u32 = 0
  return total
}
```

```errors
there is no 'let mut': every let can be assigned; remove 'mut'
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Body = (pos: (x: f64, y: f64), vel: (x: f64, y: f64))

func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)
func body() -> Body => ((1.0, 2.0), (3.0, 4.0))

test "binding forms" {
  let n: u32 = 17
  let half = n / 2                 // a u32, as n is
  let (q, r) = divmod(n, 5)          // by position: 3 and 2
  let (pos:, vel: v) = body()      // by name: pos, and vel bound as v
  let (a, (b, c)) = (1, (2, 3))    // nested
  (q, r) = (r, q)                  // existing variables: a swap
  assert half == 8
  assert q == 2
  assert r == 3
  assert pos.x + v.y == 5.0
  assert a + b + c == 6
}
```

```ents
global (lo, hi) = (1:u32, 2:u32)
```

```errors
global destructuring is not supported yet
```

```ents
func f() -> u32 {
  let y: u32
  return y
}
```

```errors
'y' may be unassigned here: assign it on every path before reading it
```

```ents
func pair() {
  let (p, q): (u32, u32)
}
```

```errors
a declaration without a value needs one variable name
```

```ents
func missing_type() { let x }
```

```errors
a declaration needs a type or a value
```

```ents
global spare: u32
global later
```

```errors
a global takes a value: global spare: u32 = 0
a global needs a type or a value
```

```ents
func f() -> u32 {
  let a, b = (1:u32, 2:u32)
  return a
}
```

```errors
a let takes several names in parentheses: let (a, b) = v
```

```ents
func f() -> u32 {
  let (a, _, c) = (1:u32, 2:u32, 3:u32)
  let (x, y) = (1:u32, 2:u32, 3:u32)
  return a + c + x + y
}
```

```errors
tuple has 3 fields, but pattern has 2
```

<!-- spec:end -->

**How an expression gets its type.** Types are inferred from the operands up. A type is concrete (`u8`, `i32`, `f64`, a struct, a pointer, …) or a **literal type**, a set of exact values. An integer literal value outside the combined range of the integer types (−2^63 through 2^512−1) is an error. Float values use `f64` precision. Each decimal leaf keeps its own rounding information until it takes a type. The type of `1` is `1`. The type of `if p { 1 } else { 2 }` is `1|2`. With `a: u8`, the tuple `(1, a)` has type `(1, u8)`. The array `[1, 2, 300]` has type `[3](1|2|300)`.

**Places are concrete.** A variable, a parameter, a field, a global and a generic's type parameter always have concrete types. A `let` fixes its type at its declaration. No later use or write changes it. A [`def`](#31-definitions-def) can name a literal.

**1. A literal type takes the concrete type it meets, of its own kind.** Every value must fit. Integer literal types take only integer types and float literal types take only float types. Mixing the two is an error. With `x: f64`, write `x * 2.0` and `x < 1.0`. With `n: i32`, write `x * n to f64` or `n to f64 * 0.2` ([2.10](#210-type-conversions)). A literal type meets the type of the other operand, a concrete member of a set in rule 2, or a written type. A written type includes a `let` or global's declared type, an assignment target, a parameter, a field, the result type for a `return` or expression body, and the type of `x` in `x op= e`.

An operator on literal types gives the literal type of every possible result. The compiler evaluates every combination and drops duplicates. Thus `(1|2) + 3` gives `4|5`, `(1|2) * (1|10)` gives `1|2|10|20`, `2 * 3` gives `6`, and `7 / 2` gives `3`. Unary operators, `abs`, `min` and `max` work the same way. An arithmetic, bitwise or unary operator, `abs`, `min` or `max` on literal types takes operands of at most 256 distinct values each, and gives at most 256 (`too many values: write a type`). Nothing else has such a limit: a table may hold any number of different values. Comparisons give concrete `bool`. Rotations default their literal operands first. A [cast](#explicit-casts) converts the value to its written type, so a literal operand first takes its default and must fit.

The checker tests every value of a literal type for operations that can fail. A [divisor](#41-arithmetic-operators) must be nonzero after rounding to the computation type (`1.0e-60` rounds to zero in `f32`). A [float cast to an integer](#explicit-casts) must fit after truncation. A [shift or rotation count](#42-bitwise-operators) must be nonnegative and below the width when there is one. These checks apply only to literal types. A concrete operand follows the run-time rules even when the compiler knows its value. For example, `1 / (0:i8)` compiles and traps when executed.

With no concrete type to meet, a literal type defaults to `i32` for integers or `f64` for floats. This applies to an unannotated place, a discarded expression (including an unselected tuple field, a deferred result or a discarded branch tail), a binding introduced by `if let` or `??`, an untyped loop count or address offset, a comparison between literal types, a shift count and literal arguments that alone decide a generic type parameter. A value outside the default needs a written type, as in `5000000000:i64`.

An integer must be in range. A float literal at a float type rounds once to nearest and must be in range, so `let x: f32 = 0.1` is fine. The check follows the expression through parentheses and through each component of a composite. Every operand and intermediate result of a literal operation must fit the computation type exactly. Folding changes none of these checks. Neither `(if p { 200 } else { 201 }) + 100 - 100` nor `(200 + 100) - 100` fits a `u8`, because 300 is out of range.

**2. Concrete operands must agree.** In arithmetic, bitwise operations, comparisons, `min` and `max`, the operands must have the same type or one must [widen](#implicit-widening) to the other. A set works the same way. A set consists of the completing branches of an `if`/`elif` chain (including variant patterns in `if let` and `elif let`), the elements of an array literal, or the arguments given for one type parameter. An `if` at the end of a branch, even in parentheses, contributes its branches to the same set as an `elif`. A branch contributes a value only if control reaches its end. If evaluating a condition always exits, neither its branch nor any later branch contributes. An unconditional `return`, `break` or `continue`, a loop without a break, or a conditional whose every path exits prevents that. The checker still checks unreachable statements for errors.

For numbers, the concrete members must be of the same kind and one of their types must accept all the others by widening. Otherwise write a cast. The compiler never invents a third numeric type. A range never makes the agreed type narrower: a `u8` and a `u16#200` agree on `u16`, though every value of the `u16#200` is a `u8`, since the agreed type is the one an operator computes in, and a sum at `u8` would wrap where one at `u16` does not. A range ([Ranged Integers](#ranged-integers)) is a fact about a value, not a type to compute in: the values of a set keep the larger of their bounds in the agreed type, a constant's being its value plus one, and an operator's operands agree on the plain type. Only the result of a literal operation must fit the range. Its operands take the base type. An inferred type argument takes the agreed type without its range, or its parts' (`id((x & 7, n))` is `id((u32, u32), …)`), while an explicitly written type argument can keep a range ([8.2](#82-calling-a-generic-function)). With `a: u8` and `d: u32`, `if 1 < d { a } else { d }` is a `u32#256`, as `d` is a `u32#2` in its branch, and `if p { d % 8 } else { 9 }` is a `u32#10`. Literal members take the agreed type. With only literals the set gives their union. Agreement applies recursively to each tuple field and array element. A written struct type or a concrete struct member fixes field order. A tuple literal supplies those fields by position or by name. Without such a layout, the field orders must agree. String tables such as `["a", "bc"]` follow the separate memory layout rule for slices in [9.5](#95-array-type-conversions).

A unary operator keeps its operand's base numeric type, and a shift or rotation keeps its left operand's base numeric type. The [range rules](#ranged-integers) determine the result's range. A literal left operand with a concrete count defaults first. Float builtins such as `sqrt` require floats. Cast a concrete integer explicitly. Float literal operands meet the float operand's type or default to `f64`.

**3. A destination receives the computed value and can widen it within its kind** ([2.10](#implicit-widening)). A destination never changes how a concrete value is computed. A literal reaching it follows rule 1. The compiler follows the value through branch tails, parentheses, tuple fields and register-array indices to the elements and operator operands that produce it. A comparison's operands and a shift count have their own types. The compiler may emit a constant expression as one instruction. A single possible value does not make a read or call disappear or qualify an expression as a constant initializer. A tuple's other parts still run in order. A fixed `.len` still evaluates its receiver. An addressed literal takes its layout from the pointer, slice or optional it meets, even inside a composite or through a projection. With `p: *i64`, both `p == &1` and `&1 == p` lay out an `i64`. With `def n = 5`, `&n` is `&5`. Without one its contents take their default types.

**A literal is the same literal wherever it is written**: directly, at the end of a branch, as an element or a field of another literal, or in a generic's argument. The compiler asks what a value may still become of the expressions that produce it, so the members of a set agree alike in each of these places, and an addressed literal that has agreed with the others of its set can still meet, with them, the type the whole set does. It is laid out once, for the type it has in the end, from its values as they are written: a `0.1` in a cell that first met `f32` cells is not rounded where the whole set is of `f64`s. (The elements of one array literal agree before anything else: the `0.1` of `[0.1, 0.0:f32]` is an `f32`, wherever the array is given.) What is a value already, a variable or a call's result, keeps its type in all of them.

The memory of an addressed literal is made by the literal, so a value stored in it widens as an element of an array does: with `x: u8`, `[&[x], &[3:i64]]` is a `[2]*[1]i64` that stores `x` as an `i64`, as `let t: *[1]i64 = &[x]` does. Memory that exists already is never widened: with `q: *[1]u8`, `[q, &[y]]` with a `y: i64` is an error, since `q` points to a `u8`.

<!-- spec:begin compile -->

```ents
func first(comptime T: type, p: (T, T)) -> T => p.0

func rows(p: bool) -> i64 {
  let x = if p { [&[1], &[2, 3]] } else { [&[4, 5, 6], &[7:i64]] }     // a [2][]i64
  return x[0][0] ?? 0
}
func nested() -> i64 {
  let y = [[&[1], &[2, 3]], [&[4, 5, 6], &[7:i64]]]                    // a [2][2][]i64
  return y[1][0][2] ?? 0
}
func twice() -> i64 {
  let z = [[&(1:u8), &2], [&(3:i64), &4]]      // *u8s in the first row, until the rows agree on *i64
  return z[0][1].*
}
func cell(p: bool) -> i64 => first(if p { (&1, &(2:i64)) } else { (&3, &(4:i64)) }).*

test "a literal agrees alike wherever it is written" {
  assert rows(true) == 1 && rows(false) == 4
  assert nested() == 6 && twice() == 2
  assert cell(true) == 1 && cell(false) == 3
}
```

```ents
func stored(x: u8) -> i64 {
  let t = [&[x], &[3:i64]]                     // the literal's own memory: x is stored as an i64
  return t[0][0] + t[1][0]
}
func exact(p: bool) -> f64 {
  let t = if p { [&[16777217.0], &[0.0:f32]] } else { [&[0.1], &[0.0:f64]] }
  return t[0][0]                               // no f32 holds 16777217.0, and the cells are f64s
}

test "a literal's memory is made for the type its set has" {
  assert stored(200) == 203
  assert exact(true) == 16777217.0 && exact(false) == 0.1
}
```

```ents
func existing(q: *[1]u8, y: i64) -> i64 {
  let t = [q, &[y]]                            // q's memory is there already, and holds a u8
  return t[0][0]
}
```

```errors
cannot assign i64 to u8
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func times(x: f64) -> f64 => x * 2.0
func divide(p: bool) -> f64 => (if p { 7.0 } else { 9.0 }) / 2.0

test "float literals meet floats" {
  let y: f32 = 1.0
  assert times(y) == 2.0
  assert divide(true) == 3.5 && divide(false) == 4.5
  assert sqrt(2.0) > 1.0
}
```

```ents
func times(x: f64) -> f64 => x * 2
func below(x: f64) -> bool => x < 1
func divide(p: bool) -> f64 => (if p { 7 } else { 9 }) / 2
func mixed(p: bool) {
  let y: f32 = 1
  let a = 1 + 1.5
  let b = if p { 1 } else { 1.5 }
  let c = sqrt(2)
  let d = [1, 2.0]
}
```

```errors
integer literal at f64: write 2.0
integer literal at f64: write 1.0
integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction
integer literal at f32: write 1.0
integer and float literals do not mix: write 1.0
integer and float literals do not mix: write 1.0
sqrt: integer literal at f64: write 2.0
integer and float literals do not mix: write 1.0
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func sums(a: u8, b: u16, p: bool) -> (u8, u16, u8, u8, u32) {
  let z: u8 = if p { 1 } else { 2 }    // 1|2 meets u8
  let v: u8 = (1, a).0                 // the field has type 1
  let y: u32 = a + a                   // computed in u8, then widened
  return (a + 1, a + b, a + (if p { 1 } else { 2 }), v + z, y)
}

func hits(count: u8, hit: bool) -> u8 {
  count = count + (if hit { 1 } else { 0 })
  return count
}

func choice(p: bool) -> i32 {
  let n = (if p { 1 } else { 2 }) + 3  // 4|5 defaults to i32
  return n
}

test "operands decide" {
  let (one, wide, sum, fields, y) = sums(200, 300, false)
  assert one == 201 && wide == 500     // u8 and u16, a widens for the second
  assert sum == 202 && fields == 3
  assert y == 144
  assert hits(7, true) == 8
  assert choice(true) == 4 && choice(false) == 5
  assert 7 / 2 == 3
}
```

A signed integer never widens to an unsigned one, and an unsigned integer widens to a signed one only when the signed type is wider. So neither `u8` nor `i8` widens to the other. Write `a as i16 + s`. For the mask below write `x & ~7:u32`, which complements a `u32`.

```ents
func signs(a: u8, s: i8) -> i16 => a + s
func scale(a: u8) -> u16 => a * 256
func half(a: u8) -> f64 => a + 0.5
func mask(x: u32) -> u32 => x & ~7
func bad(p: bool) {
  let w: u8 = if p { 1 } else { 300 }
  let n = 5000000000
  let x: u8 = (if p { 200 } else { 201 }) + 100 - 100
}
```

```errors
mismatched operands for '+': i8 and u8 (write a cast, as in x as T)
cannot assign int(256) to u8
float literal 0.5 meets u8: write a to f64
cannot assign int(-8) to u32
cannot assign int(1|300) to u8
5000000000 doesn't fit i32: write the type it is used as, 5000000000:i64 or 5000000000:u64
cannot assign int(300|301) to u8
```

<!-- spec:end -->

The editor shows the type of each name bound with none written (a `let`'s, by position or by field, a `for`'s, an `if let`'s, an untyped `global`'s or `data`'s), as an inlay hint after the name, and hover says the same. Written in, the hints give the same program: the compiler's tests write them into every example and compare the wasm. A hint is the type as it is written where the name is bound: where a name in scope there hides a function the type is given (a parameter `hash`, for `Box(u32, hash)`) and the module has no other name for it, there is no hint, since the struct written out would be another type.

<!-- spec:begin compile -->

```ents
func narrow(x: u8) -> u8 => x

export func twice(x: u8) -> i32 {
  let total = 0                // an i32: a constant's default
  total += x                   // x widens into it
  total += x
  return total
}

func mean(xs: []u32) -> f64 {
  let total: u32 = 0           // a u32 has to be written: `let total = 0` is an i32
  for x in xs { total += x }
  return (total / xs.len) to f64       // a u32 division, then a cast
}

func fmean(xs: []u32) -> f64 {
  let total: u32 = 0
  for x in xs { total += x }
  return total to f64 / xs.len to f64  // an f64 division
}

func count(n: u32) -> u32 {
  let i: u32 = 0
  while i < n { i += 1 }
  return i
}

func joined(a: u8, b: u16, p: bool) -> bool {
  let m = if p { b } else { a }    // a widens to u16
  return m > 0
}

func signs(a: i8, b: u8, p: bool) -> i16 {
  let v = if p { b as i16 } else { a }
  return v
}

func sum(a: u8, b: u8) -> u32 {
  let s = a + b                // a u8, as a and b are: it wraps
  return s                     // and widens where it is returned
}

func five() -> bool {
  let n = 5                    // an i32
  return n > 0
}

func biggest(xs: []u32) -> u32 {
  let best: u32 = 0
  for x in xs { best = max(best, x) }
  return best
}

func search(n: u32) -> u32 {
  let lo: u32 = 0
  let hi = n                   // a u32, as n is
  while lo < hi {
    let mid = lo + (hi - lo) / 2
    if mid < 5 { lo = mid + 1 } else { hi = mid }
  }
  return lo
}

test "a variable has the type of its value" {
  assert twice(200) == 400
  assert count(3) == 3
  assert joined(1, 300, true)
  assert signs(-1, 200, true) == 200
  assert signs(-1, 200, false) == -1
  assert sum(200, 100) == 44
  assert five()
  assert biggest(&[3, 9, 4]) == 9
  assert search(4000000000) == 5
  assert mean(&[1, 2, 4]) == 2.0
  assert fmean(&[1, 2, 4]) > 2.3
  assert narrow(7) == 7
}
```

```ents
func narrow(x: u8) -> u8 => x

func f(a: u8, b: u16) -> u8 {
  let v = a
  v = b
  return narrow(v)
}

func g() -> u8 {
  let n = 1
  return narrow(n)
}

func h(big: u64) -> u64 {
  let n = 1
  n = big
  return n
}

func mixed(n: u64, m: i32) -> bool => m < n
```

```errors
cannot assign u16 to u8
argument 1: cannot assign i32 to u8
cannot assign u64 to i32
cannot assign i32 to u64
mismatched operands for '<': i32 and u64 (write a cast, as in x as T)
```

Where a value goes says nothing of how it is computed, and a constant is the number it says:

```ents
func sum(a: u8, b: u8) -> u32 => a + b              // a u8 sum, widened where it is returned
func wide(a: u8, b: u8) -> u32 => a:u32 + b         // a u32 sum: b meets a u32
func ratio(a: u8, b: u8) -> f64 => (a / b) to f64   // an integer division, then converted
func exact(a: u8, b: u8) -> f64 => a to f64 / b to f64  // an f64 division
func signed(a: u8, b: i8) -> i16 => a as i16 + b
func real(n: i32, y: f32) -> f64 => n to f64 * y           // y widens to f64
func bit(n: u32) -> u32 => 1:u32 << n               // a u32 shift, as its left operand is

func later(a: u8) -> u32 {
  let v = a + 200                // a u8, whatever comes after
  let w: u32 = v
  return w
}

test "operands decide, destinations only widen" {
  assert sum(200, 100) == 44
  assert wide(200, 100) == 300
  assert ratio(7, 2) == 3.0
  assert exact(7, 2) == 3.5
  assert signed(200, -100) == 100
  assert real(3, 0.5) == 1.5
  assert bit(31) == 2147483648
  assert later(100) == 44
}

global calls: i32 = 0
func tick() -> i32 {
  calls += 1
  return calls
}
func effect() -> i64 => ((1, tick()), tick()).0.0
func product(p: bool, q: bool) -> u8 => (if p { 1 } else { 2 }) * (if q { 1 } else { 10 })

test "literal products and tuple fields" {
  assert effect() == 1 && calls == 2
  assert product(true, true) == 1 && product(true, false) == 10
  assert product(false, true) == 2 && product(false, false) == 20
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func wide() -> i64 => [(1, 2), (3, 5000000000)][0].1
type Point = (x: i32, y: i32)
func named() -> i32 => [Point(1, 2), (y: 3, x: 4)][1].x
func address() -> u64 => max((1 as [*]u8) as u64, 0)
func small(p: bool) -> u8 => (if p { -0.5 } else { 255.5 }) to u8

test "each element takes the agreed type" {
  assert wide() == 2 && named() == 4
  assert 1 + [300; 2][0] == 301
  assert -[300; 2][0] == -300
  assert max([300; 2][0], 1) == 300
}

test "addresses and rotations are computed when the program runs" {
  assert address() == 1
  assert 1 <<< 3 == 8
  assert small(true) == 0 && small(false) == 255
}
```

```ents
def pointer = 8 as [*]u8
def rotated = 1 <<< 3
func size() -> u32 => sizeof([1 <<< 3]u8)
func left() -> u8 => 1 + [300; 2][0]
func right() -> u8 => [300; 2][0] + 1
func cast(p: bool) -> u32 => (if p { -1.5 } else { 0.0 }) to u32
func shift(p: bool) -> u8 => 1:u8 << (if p { 0 } else { 8 })
func turn(p: bool) -> i32 => 1 >>> (if p { -1 } else { 0 })
func first(a: u8) -> u8 => (a, 2147483648).0
func huge() -> u512 => 1 << 600
func count() -> i32 => 1 << 9999999999
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
array length must be a compile-time constant
cannot assign int(301) to u8
cannot assign int(301) to u8
-1.5 is out of the range of u32
shift count 8 is not below the width of u8, 8 bits
shift count -1 is negative
2147483648 doesn't fit i32
integer literal outside the range -2^63 to 2^512-1
9999999999 doesn't fit i32
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func exit(x: u32) -> u32 => if x < 2 {
  if x == 1 { return 123 } else { return 456 }
} else { x }

func read(xs: *[4]u8, x: u32, p: bool) -> u8 => if p {
  let i = x & 3
  xs[i]
} else { 0 }

func discard(p: bool) {
  if p { if p { 1 } else { 300 } } else { 1.0 }
}

func pick(comptime T: type, xs: []T, alt: T) -> T => alt
def small = 128 as i8
def medium = 32768 as i16
data letters = [7:u8, 8, 9, 10]

test "only completing branches contribute a value" {
  assert exit(0) == 456 && exit(1) == 123 && exit(2) == 2
  assert read(letters, 6, true) == 9 && read(letters, 6, false) == 0
  let x: u32 = 7
  let i = x & 3
  assert letters[i] == 10
  assert small == -128 && medium == -32768
  discard(true)
  discard(false)
  let v = if x == 0 { 1 } else { 300 }
  assert v - 301 == -1
  assert pick(&[1, 2], 5) == 5
  let rows = [[1, 2], [3:u8, 4]]
  assert rows[0][0] + 254 == 255
}
```

```ents
def overflow32 = -2147483648:i32 / -1
def overflow64 = -9223372036854775808:i64 / -1
func div() -> i32 => 1 / ((-128:i8 / -1) * 2)
func high() -> u8 => (300.5:f64) to u8
func low() -> u32 => (-1.5:f32) to u32
func pick(comptime T: type, xs: []T, alt: T) -> T => alt
func bare() -> i32 => pick([1, 2], 5)
func a(x: i32, y: u64, z: u8) { let values = [x, y, z] }
func b(x: i32, y: u64, z: u8) { let values = [z, y, x] }
```

```errors
2147483648 does not fit i32: a constant does not wrap
9223372036854775808 does not fit i64: a constant does not wrap
128 does not fit i8: a constant does not wrap
argument 1: a literal is laid out in memory only where written so: write `&[1, 2]` for a []i32
elements have different types: i32, u64 and u8 (write a cast, as in x as T)
elements have different types: i32, u64 and u8 (write a cast, as in x as T)
```

<!-- spec:end -->

A value of a struct, tuple or array type is never widened ([2.10](#implicit-widening)).

**Definite assignment.** A simple assignment or an assignment through a pattern gives each target a value after evaluating the right side. Reading a field, taking an address and using the shorthand `x:` all use the variable. A compound assignment reads the old value first. Even a load or store of zero bytes evaluates its address. A repeat `[v; n]` with zero elements never evaluates `v`. Where a generic supplies the count, the compiler checks assignment with the count of each instance. The compiler tracks whole variables. Assign a whole struct before writing one of its fields.

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

func distance_squared(p: Point) -> f32 {
  let x: f32
  let y: f32
  (x:, y:) = p
  x *= x
  return x + y * y
}

test "one assignment gives both names a value" {
  assert distance_squared(Point(3.0, 4.0)) == 25.0
}
```

```ents
type Point = (x: f32, y: f32)
func bad() {
  let count: u32
  count += 1
  let x: u32
  x = x + 1
  let a: u32
  let b: u32
  (a, b) = (1, a)
  let p: Point
  p.x = 1.0
}
```

```errors
'count' may be unassigned here
'x' may be unassigned here
'a' may be unassigned here
'p' may be unassigned here: assign the whole variable before writing a part
```

```ents
func address() {
  let x: u32
  let p = &x
}
```

```errors
'x' has no address: a variable is held in registers
'x' may be unassigned here
```

<!-- spec:end -->

After an `if` chain, a variable is assigned if it is assigned on every path that continues. Without an `else` there is a path past all the branches, unless the `if let` chain covers every variant. A path that returns, traps, or loops forever never reaches the next statement. It traps at `unreachable`, at `assert false`, and at an operation the compiler knows always traps: an integer `/`, `%`, `/=` or `%=` by a constant zero of a type (`n / 0:u32`; an untyped `0` there is an error), and a `to` of a constant float to an integer that cannot hold it (`(5.0e9:f64) to u32`). A `while` or `for` body may run zero times. A `loop` can end only at a `break` that leaves it, so every such break counts. A `continue` starts the next pass. A `do` ends at its end and at each `break` that leaves it, unnamed or by its name from inside loops and dos in it: a variable is assigned after a `do` where it is assigned on every path that reaches the `do`'s end, by falling off its body or by one of those breaks ([`do` and Labels](#do-and-labels)). A named `break` out of a loop is a path out of that loop too, and does not reach the statement after it.

<!-- spec:begin compile -->

```ents
enum Side { Left, Right }

func direction(s: Side) -> i32 {
  let step: i32
  if let Left = s { step = -1 }
  elif let Right = s { step = 1 }
  return step
}

func choose(n: u32) -> u32 {
  let x: u32
  if n == 0 { return 7 }
  elif n == 1 { x = 8 }
  elif n == 2 { assert false }
  elif n == 4 { unreachable }
  elif n == 5 { n / 0:u32 }      // always traps
  elif n == 6 { let t = (5.0e9:f64) to u32 }
  else { x = 9 }
  return x
}

func next(n: u32) -> u32 {
  let x: u32
  loop {
    if n == 0 {
      x = 1
      break
    }
    n -= 1
    continue when n > 1
    x = n
    break
  }
  return x
}

// The first i below n with i * i >= x, or n.
func root_below(x: u32, n: u32) -> u32 {
  let r: u32
  do found {
    for i in n {
      if i * i >= x {
        r = i
        break found              // r is assigned on this path
      }
    }
    r = n                        // and on the path that falls off the end
  }
  return r
}

test "only paths that reach the read count" {
  assert root_below(10, 8) == 4 && root_below(100, 8) == 8
  assert direction(Left) == -1 && direction(Right) == 1
  assert choose(0) == 7 && choose(1) == 8 && choose(3) == 9
  assert next(0) == 1 && next(1) == 0 && next(4) == 1
}
```

```ents
func incomplete(c: bool) {
  let x: u32
  if c { x = 1 }
  assert x == 1
  let y: u32
  while c { y = 2 }
  assert y == 2
  let z: u32
  for i in 3 { z = i }
  assert z == 2
  let last: u32
  loop {
    break when c
    last = 4
    break
  }
  assert last == 4
  let r: u32
  do d {
    break d when c               // leaves the do with r unassigned
    r = 1
  }
  assert r == 1
  assert x + r == 2              // x and r are said once each
}

func captured() -> u32 {
  let x: u32
  func put() { x = 5 }           // put takes x where it is declared
  put()
  return x
}

func named(n: u32) -> u32 {
  let x: u32
  let unreachable = 5            // a name now, which ends no path
  if n == 0 { unreachable } else { x = 1 }
  return x
}
```

```errors
'x' may be unassigned here
'y' may be unassigned here
'z' may be unassigned here
'last' may be unassigned here
'r' may be unassigned here
'x' may be unassigned here: a nested function captures it where the function is declared, so assign it before that
'x' may be unassigned here: assign it on every path before reading it
```

<!-- spec:end -->

On the true path of `a && b`, both operands ran. The same holds on the false path of `a || b`. An assignment in `b` counts on those paths. On the other path, `a` alone may have decided the condition.

<!-- spec:begin compile -->

```ents
func choose(c: bool, d: bool) -> u32 {
  let x: u32
  if c && if d { x = 1 true } else { x = 2 true } {
    return x
  }
  let y: u32
  if c || if d { y = 3 false } else { y = 4 false } { return 0 }
  return y
}

test "the condition had to evaluate its right side" {
  assert choose(true, true) == 1 && choose(true, false) == 2
  assert choose(false, true) == 3 && choose(false, false) == 4
}
```

```ents
func skipped(c: bool) {
  let x: u32
  if c || if c { x = 1 true } else { x = 2 false } { assert x > 0 }
  let y: u32
  if c && if c { y = 1 true } else { y = 2 false } {} else { assert y > 0 }
}
```

```errors
'x' may be unassigned here
'y' may be unassigned here
```

<!-- spec:end -->

A [nested function](#nested-functions) takes its captures as arguments. Each capture must already have a value where the function is declared, even if its first call comes later. A [deferred call](#defer) reads its arguments at each exit from its block, including an early return, break or continue. A trap runs no defers.

<!-- spec:begin compile -->

```ents
global seen: u32 = 0
func note(n: u32) { seen = n }

func record() {
  let x: u32
  defer note(x)
  x = 4
  func double() { x *= 2 }
  double()
}

test "the deferred argument is read at exit" {
  record()
  assert seen == 8
}
```

```ents
func note(n: u32) {}
func too_soon(c: bool) {
  let x: u32
  func read() -> u32 => x
  let y: u32
  defer note(y)
  return when c
  x = 1
  y = read()
}
```

```errors
'x' may be unassigned here
'y' may be unassigned here
```

```ents
func note(n: u32) {}
func passes() {
  for i in 3 {
    let x: u32
    defer note(x)
    continue when i == 1
    x = i
  }
}
```

```errors
'x' may be unassigned here
```

<!-- spec:end -->

Each pass through a `let` starts fresh. A declaration without an initializer starts unassigned again. To carry a value across iterations, declare it before the loop, as with `total` below.

<!-- spec:begin compile -->

```ents
func last_even(xs: []u32) -> u32 {
  let found: u32 = 0
  for x in xs {
    if x % 2 == 0 {
      found = x
    }
  }
  return found
}

func counts(n: u32) -> u32 {
  let total: u32 = 0
  for _ in n {
    let seen: u32 = 0              // 0 again on every pass
    seen += 1
    total += seen
  }
  return total
}

test "a variable starts at its initial value" {
  assert last_even(&[3, 8, 5, 4, 7]) == 4
  assert last_even(&[1, 3]) == 0
  assert counts(3) == 3
}
```

<!-- spec:end -->


A `let` declares a variable seen from the `let` to the end of the block it is in: the function's body, a branch of an `if` (`if let`, `elif`, `elif let` and `else` too), a loop's body, a `do`'s body, or a block whose value is used (`let r = if c { let y = ... }`). Once the block has ended the name is free again: two blocks one after the other, or side by side, can each declare a variable of one name, of one type or of two (two branches, the bodies of two loops). A variable is used only where it is seen: the name after its block is `unknown identifier 't': the let at 3:9 is seen to the end of its block only`. A value the code after a block needs is declared before the block, or is the block's value, `let t: u32 = if c { 1 } else { 2 }`. Its name is its own: it can't be the name of a parameter or another variable seen there, nor of a global, an imported one too, a `def` or a `data` block of the module (`'count' is already declared in this scope`), nor of a nested function of its function, declared before or after it (`'count' is already declared in 'f': a nested function's name is its own in the whole function that declares it`, [Nested Functions](#nested-functions)). A function of the module, imported or not, has no value: a `let` of its name, like a parameter of it, hides it from there to the end of the block, so `let port = port(x)` calls the function and `port` is then the variable. The error ends with where the first declaration of the name is, as the line and column of the name there (the name a `let`, a parameter or a binding declares; the name after the keywords of a declaration of the module, the `k` of `def k`; an import's local name): `'t' is already declared in this scope (first declared at 3:9)`. A `let` in an inner block cannot take the name of a variable of a block around it, as in `hide` below: it would hide that variable for the rest of the block. So do the errors of a loop variable and an `if let` or `elif let` binding that take a name already seen ([5.2](#52-loops)), of a parameter with a def's name ([3.4](#34-functions)), and of a nested function, or a parameter or variable of one, that takes a name already declared ([Nested Functions](#nested-functions)). A third declaration of the name, and every later one, is told the place of the first, not of the one refused before it. In an instance of a generic the place is in the generic's source; told in another module, as the error of an instance of an imported generic is told at the call that asked for it ([8.8](#88-generics-across-modules)), it names its file, `(first declared at lib.ents:3:7)`, or, where another module of the program has a file of that name, its path from the directory of the file the program is built from, `(first declared at x/lib.ents:3:7)`. A nested function reads and assigns the variables of the function around it that are declared before it ([Nested Functions](#nested-functions)). The variables of a loop and of an `if let` or `elif let` are seen in their body only too, and hide a function of their name there ([5.2](#52-loops)).

<!-- spec:begin compile -->

```ents
func pick(c: bool) -> u32 {
  if c {
    let t: u32 = 1
    return t
  } else {
    let t: u64 = 2                 // another t, of another type
    return t to u32
  }
}

func widest(xs: []u32, ys: []u32) -> u32 {
  let w: u32 = 0
  for x in xs {
    let d = x * 2
    w = max(w, d)
  }
  for y in ys {
    let d = y * 3                  // the first d is no longer seen
    w = max(w, d)
  }
  return w
}

func size(n: u32) -> u32 => n * 4

func sizes(n: u32) -> u32 {
  let size = size(n)               // hides the function from here on
  return size + 1
}

test "a let is seen to the end of its block" {
  assert sizes(2) == 9
  assert pick(true) == 1 && pick(false) == 2
  assert widest(&[1, 4], &[3]) == 9
}
```

```ents
func maybe(c: bool) -> u32 {
  if c {
    let t: u32 = 1
  }
  return t
}

func hide(c: bool) -> u32 {
  let t: u32 = 1
  if c {
    let t: u32 = 2
  }
  let t: u32 = 3
  return t
}
```

```errors
unknown identifier 't': the let at 3:9 is seen to the end of its block only
't' is already declared in this scope (first declared at 9:7)
't' is already declared in this scope (first declared at 9:7)
```

A declaration of the module's that a name clashes with is said where its name is written, an import's local name too, from the host or from another module, and a function a `test` declares as well. `log`, a function, is hidden:

```ents
import "env" (
  "width" global width: i32
  "log" func log(x: i32)
)
import "./lib" "total" global total: u32

def limit = 8
global count: u32 = 0

func f() -> u32 {
  let width = 1
  let log = 2
  let total = 3
  let limit = 4
  let count = 5
  return 0
}
test "t" {
  func helper() -> u32 => 1
  let helper = 2
}
func g(comptime T: type, x: T) -> u32 {
  let x = 1
  return 0
}
func divide(n: u32, d: u32) -> (q: u32) {
  let q = n / d                  // q is a result: assign it
}
```

```errors
'width' is already declared in this scope (first declared at 2:18)
'total' is already declared in this scope (first declared at 5:31)
'limit' is already declared in this scope (first declared at 7:5)
'count' is already declared in this scope (first declared at 8:8)
'helper' is already declared in test "t": a nested function's name is its own in the whole test that declares it (first declared at 19:8)
'x' is already declared in this scope (first declared at 22:26)
'q' is already declared in this scope (first declared at 26:33): 'q' is a named result; assign it, q = …
```

<!-- spec:end -->

**Globals.** A `global` is a variable of the module. It keeps its value from one call into the module to the next, and every function of the module reads and assigns it. Each is a mutable wasm global; one of a type that takes several wasm values (a slice, a struct, a wide integer) is that many wasm globals, one for each value, so it works as a local of the same type does. A global can be of any value type. A global imported from the host is read-only ([7.1](#71-imports)); one is exported with `export global` ([7.2](#72-exports)). A value that never changes is better a `def`, which costs nothing.

A global starts as its initializer:

<!-- spec:begin compile -->

```ents
type Size = (w: i32, h: i32)

global order: []i32 = &[]          // two wasm globals: the pointer and the length
global size: Size = Size(3, 4)     // one for each field
global scratch: Size = Size(0, 0)

data primes = [2:i32, 3, 5, 7]

func keep(list: []i32) -> u32 {
  order = list
  size.h += 1
  scratch = size
  return order.len
}

test "a global keeps its value between calls" {
  assert order.len == 0
  assert scratch.w == 0
  assert keep(primes) == 4
  assert scratch.h == 5
  assert keep(primes) == 4
  assert scratch.h == 6
}
```

<!-- spec:end -->

A `global` follows the same defaults as a `let`. Write `global big: i64 = 2147483648` or `let t = (3000000000:i64, 1)`. The latter is an `(i64, i32)`.

A global's initializer is a constant: its value is known when the module is laid out, so each wasm global starts as one `const` instruction. That is an expression of literals, defs, `sizeof(T)` and lengths (as for a `def`, [3.1](#31-definitions-def): `global n: u32 = table.len`), and of the [addresses of data](#addresses-in-static-storage) below. For a global of several values it's a constructor, tuple or array of those, or a string, a `data` array or a range of one for a slice. It sees only the defs and data declared above it, and never another global (`global initializer must be a compile-time constant`, and for one [with no value](#globals-with-no-value) also why: `'gen' has no value until the program sets it`). The compiler works out each value, so it can be written as it's meant:

<!-- spec:begin compile -->

```ents
def page = 64 * 1024
data table = [1:u16, 2, 3]

global limit: u32 = 4 * page     // 262144
global ratio: f64 = 2.0 / 3.0
global mask: u32 = 0xFFFFF << 12
global span: (u32, f64) = (4 * page, 1.0 / 4.0)
global bits: u32 = -1 as u32     // 4294967295
global low: u8 = 300 as u8       // 44, as the cast gives at run time
global bytes: [*]u8 = table as [*]u8
global halves: f64 = (7 / 2) to f64       // 3.0: integer constants stay integers
global real: f64 = 7.0 / 2.0       // 3.5
global pairs: i32 = 7 / 2        // 3
global size: u32 = table.len * sizeof(u16)   // 6
data buf: *mut [8]u8 = mut [0; 8]
global at: [*]mut u8 = buf       // buf's address
global wide: (u64, f64) = (table.len, table.len to f64)   // both constant

test "an initializer is worked out as the program would" {
  assert limit == 262144
  assert mask == 0xFFFFF000
  assert span.1 == 0.25
  assert bits == 4294967295
  assert low == 44
  assert bytes[2] == 2
  assert halves == 3.0 && real == 3.5
  assert pairs == 3
  assert size == 6
  at[1] = 7
  assert buf[1] == 7
  assert wide.0 == 3 && wide.1 == 3.0
}
```

<!-- spec:end -->

A global follows the same rules. For example, `global r = 1.0 / (0.0:f64)` starts at positive infinity because the divisor is concrete. `7 / 2` starts an `i32` at 3, `(7 / 2) to f64` gives 3.0 and `7.0 / 2.0` gives 3.5. The sum in `global b: u8 = 200 + 100` exceeds the range of `u8`, and so does `200:u8 + 100:u8`, also for a global of a wider type ([4.1](#constants-do-not-wrap)).

#### Addresses in Static Storage

The compiler decides where data lies, so it knows every address in it. A global's initializer, and a value in `data`, can be anything worked out from such an address with no load from memory:

| Written | Its value |
|---|---|
| `a`, `a.ptr`, `&a[0]` | the address of the data |
| `&a[3]`, `&p.pos.y`, `&grid[1][2]` | an element's, a field's or a row's address, at constant indexes |
| `a[..4]`, `a[4..8]` | a range with constant bounds: an address and a length |
| `a.u32`, `view(Pt, a)` | a type view ([4.6](#type-views)) |
| `(a as [*]i32) + 32` | a many-pointer moved by a constant |
| `a as u32`, `(&a[32]) as [*]mut Land` | a cast: an address is a pointer or a number |
| `(a as u32) + 128`, `(a as u32) >> 16` | arithmetic on the number, with the operators a `def` takes |

`a` is the name of data or a literal laid out where it is written (`"hello"[1..3]`). Each is the value the same expression has in a function, so an index or a range outside a `*[N]T` is the same error, and data that is constant gives a constant pointer. On data whose type is a slice, `&s[i]` and `s[a..b]` are optionals as ever: none where they are out of range.

A literal whose address a global or data holds, a string or any literal written `&` (`global g = &[1:u32, 2]`), is laid out at the place of that global or data, among the module's `data` in the order they are written ([9.0](#90-data-layout)). One that is only measured is not laid out: `global n = "abc".len` is 3, with no string.

<!-- spec:begin compile -->

```ents
type Land = (owner: i32, troops: i32)
type Board = (count: u32, seats: [4]i32, at: (x: i32, y: i32))

data arena = mut [0:i32; 64]
data board: *mut Board = mut (3, [0; 4], (5, 6))
data name: []u8 = "encantis"

global second: *mut i32 = &arena[1]
global lands = view(Land, arena[32..])              // a []mut Land of 16
global table = (&arena[32]) as [*]mut Land          // the same, with no length
global rest = (arena as [*]mut i32) + 32
global head = arena[..4]
global bytes: [*]mut u8 = arena.u8
global maybe: ?*mut i32 = &arena[2]
global y = &board.at.y
global seats = board.seats[1..3]
global page: u32 = (arena as u32) >> 16
global both: (*i32, []i32) = (&arena[1], arena[2..4])
global word: ?[]u8 = name[2..5]
global past: ?*u8 = &name[8]                        // none: the name has 8 bytes

data rows: *[2][]u8 = [name[..], "static"[1..3]]
data link: *(p: *mut i32, at: u32) = (&arena[3], (arena as u32) + 12)

test "an address in data is a constant" {
  second.* = 7
  assert arena[1] == 7 && both.0.* == 7
  table[1].troops = 9
  assert arena[35] == 9 && rest[3] == 9
  assert (lands[1] ?? Land(0, 0)).troops == 9
  assert lands.len == 16 && head.len == 4 && both.1.len == 2
  assert bytes[4] == 7
  if let p = maybe { assert (p as u32) - (arena as u32) == 8 } else { assert false }
  assert y.* == 6
  assert seats.len == 2 && (seats.ptr as u32) == ((&board.seats[1]) as u32)
  assert page == 0
  assert (word ?? "").len == 3 && past == none
  assert rows[0].len == 8 && (rows[1][0] ?? 0) == 't'
  assert (link.p as u32) == link.at
}
```

```ents
data a = [1:u8, 2, 3]

global past = &a[3]
global wide = a[1..5]
global writes: *mut u8 = &a[1]
global load = a[1]
global moved = &a[load]
def at = (a as u32) + 1
```

```errors
index 3 out of bounds for *[3]u8
range 1..5 is out of bounds for *[3]u8
cannot assign *u8 to *mut u8
global initializer must be a compile-time constant
global initializer must be a compile-time constant
def value must be a compile-time constant
```

<!-- spec:end -->

What reads memory is no constant, also where the data never changes: an element (`a[1]`), a field, `p.*`. Nor is a call, another global, an integer division by an address or of one by -1, a shift by an address (`1 << (a as u32)`), or a float made from one converted to an integer (`((a as u32) to f64) to u32`): what these give, or whether they trap, depends on where the data lies. Assign such a value in a function. A `def` is a number the program is compiled with, before anything is laid out, so no address is one ([3.1](#31-definitions-def)).

#### Globals with No Value

**A global may leave out its value if no value of its type can be written without an address.** That is a type that is a plain pointer (`*T`, `*[N]T`, `*[!]T`, `[*]T`, mutable or not), a struct, tuple or fixed array with one in any part, or an enum with one in every variant. A brand of such a type is one too, `type Gen = brand *mut Rng` ([2.13](#213-brands)), and a brand of a number is not: its value is written as the number's, `global id: Id = 0`. It is for what an init call sets before anything reads it:

<!-- spec:begin compile -->

```ents
type Rng = (state: u32)

global gen: *mut Rng              // set by init, before anything reads it

export func init(p: *mut Rng) { gen = p }

func draw() -> u32 {
  gen.state = gen.state * 1103515245 + 12345
  return gen.state >> 16
}

data own: *mut Rng = mut (state: 1)

test "a generator that is made" {
  init(own)
  assert draw() == 16838
}
```

<!-- spec:end -->

No number stands for "no pointer yet": a plain pointer is never 0 ([2.5](#25-pointer-types)), so `0 as *mut Rng` is an error. Where the program can run with no pointer, the type is `?*mut Rng`, and each use says what happens then. Where there is a real first value, write it: `global gen: *mut Rng = own`.

So `global heap: (len: u32, items: [*]mut u32)` and `global ends: [2]*Node` may, and so may `global from: Source` with `enum Source { One(at: *u8), Many(at: [*]u8) }`. Any other type has a value for "nothing yet", and takes one, which the error writes: `0`, `0.0`, `false`, `none` for an optional, `&[]` for a slice (of pointers too), and for an enum a variant that holds no pointer.

Each wasm global of one starts at 0, so a part that is no plain pointer is its 0: a number 0, a bool `false`, an optional none, a slice empty, an enum its first variant. Nothing else is emitted, and the compiler doesn't check that it is set: a read of the pointer before that gives the address 0. **Only `encantis test` checks it.** There each read of a plain pointer in such a global traps while it is 0, and the report names the global and the place ([12.5](#125-running-tests)). What is checked is what is read:

- `heap.len` reads no pointer, and `heap.items` reads that one alone, whatever else is set.
- `let h = heap`, a copy of the whole, reads each of its parts, so it traps while any plain pointer in it is not set. So does giving the whole to a function.
- Of an enum, or one in a part of it, the pointers checked are those of its first variant, the one that all zeros are, while the enum is that variant. Any other variant is one that the program gave it, with its pointers.
- An assignment reads nothing: `heap.items = cells` sets that part alone.

<!-- spec:begin compile -->

```ents
type Heap = (len: u32, items: [*]mut u32)
enum Shape { Dot, Line(end: *u32) }
enum Source { One(at: *u32), Many(at: [*]u32) }

global heap: Heap                        // two wasm globals, each 0
global from: Source                      // each variant holds an address
global ends: [2]*u32
global mark: (shape: Shape, at: *u32)

data cells = mut [0:u32; 4]
data end = 7:u32

test "each part is set by itself" {
  heap.len = 1                           // reads no pointer
  assert heap.len == 1
  heap.items = cells
  let whole = heap                       // each plain pointer in it is set
  assert whole.len == 1
  ends[1] = end                          // ends[0] is not set, and not read
  assert ends[1].* == 7
  assert if let Dot = mark.shape { true } else { false }
  from = Many(cells)
  assert if let Many(at) = from { at[0] == 0 } else { false }
}

test "what one test sets stays set for the next" {
  assert heap.items[0] == 0 && ends[1].* == 7
}
```

```ents
enum Shape { Line(end: *u8), Dot }

global count: u32
global ratio: f64
global last: ?*u8
global order: []*u8
global shape: Shape
global size: (w: u32, name: []u8, row: [2]bool)
global later
global gen: *mut u32
global same: *mut u32 = gen
data list: *[1]*mut u32 = [gen]
```

```errors
a global takes a value: global count: u32 = 0 (it may leave it out only if no value of its type can be written without an address)
a global takes a value: global ratio: f64 = 0.0
a global takes a value: global last: ?*u8 = none
a global takes a value: global order: []*u8 = &[]
a global takes a value: global shape: Shape = Dot
a global takes a value: global size: (w: u32, name: []u8, row: [2]bool) = (0, &[], [false; 2])
a global needs a type or a value
global initializer must be a compile-time constant: 'gen' has no value until the program sets it
data 'list' is laid out at compile time: its values must be constants: 'gen' has no value until the program sets it
```

<!-- spec:end -->

An exported one is the same, and a host that reads it sees 0 until it is set.

### 3.4 Functions

A function declaration gives the name after `func`, then the parameters, an optional result type and the body.

- **Parameters** are separated by commas: `name: Type` each. A parameter can leave its name out, `func skip(u32, n: u32)`, and then it cannot be read: it is there to match a signature, and is a wasm parameter of the function that nothing reads. With a single unnamed parameter the parentheses can go too: `func ignore i32 -> i32 => 0`. A `comptime` parameter makes the function generic ([8. Generics](#8-generics)).
- **Results** follow `->`. Omit it or write `-> ()` for no result. Write results like parameters. Both `-> u32` and `-> (total: u32)` give the caller one `u32`. Two or more give a tuple, by position (`-> (u32, u32)`) or with fields (`-> (q: u32, r: u32)`). The signature alone decides. To return a one-field struct use its type name or write `-> ((x: u32))`. Name every result or none. A mix such as `-> (a: u32, u32)` is `name every result or none: this result has no name, and another has one`.
- **The body** can be a single expression `=> x`, which supplies the result directly. A block can use `return x` or assign its named results. A final expression on its own is evaluated and dropped. Every function has a body: there is no declaration of a signature alone, and a function without a body, or with a `;` after its signature as in C, is a syntax error at the end of its signature, `a function needs a body: '{ ... }' or '=> expr'`. Where the name is a builtin's and the function is not exported, the message adds `; 'sqrt' is a builtin, so no declaration is needed`. A host's function is imported ([7.1](#71-imports)). A generic type without its body is `a generic type needs a body: '=> T', the type it is`.
- `export` may stand before `func` ([7.2](#72-exports)).

<!-- spec:begin compile -->

```ents
func sqrt(x: f64) -> f64
func hypot(a: f64, b: f64) -> f64 => sqrt(a * a + b * b)
```

```errors
a function needs a body: '{ ... }' or '=> expr'; 'sqrt' is a builtin, so no declaration is needed
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
global calls: u32 = 0

func add(a: i32, b: i32) -> i32 {
  return a + b
}

func square(x: i32) -> i32 => x * x               // expression body

func divmod(a: u32, b: u32) -> (q: u32, r: u32) {
  return (q: a / b, r: a % b)
}

func count() {                                     // no result
  calls += 1
}

test "expression and block bodies" {
  assert add(2, 3) == 5
  assert square(-4) == 16
  let (q, r) = divmod(17, 5)
  assert q == 3
  assert r == 2
  count()
  count()
  assert calls == 2
}
```

<!-- spec:end -->

Each function is one wasm function. A parameter is one wasm parameter for each wasm value of its type (a struct one for each field, a slice its pointer and its length), the results are the function's wasm results (several where there are several). A call by name is a wasm `call`. Every function of the module is in the output, whether anything calls it or not; a generic function is there as its instances ([8.4](#84-instances)), and an inline function as its body at each call ([3.5](#35-inlining)). `divmod` above is:

```wat
(func $divmod (param $a i32) (param $b i32) (result i32 i32)
  (i32.div_u (local.get $a) (local.get $b))
  (i32.rem_u (local.get $a) (local.get $b))
)
```

A function can call any function of the module, declared above or below it, and itself: recursion is a plain wasm call on the engine's stack, and a call nested too deep traps.

**Parameters are variables.** A parameter holds a copy of its argument: assigning the parameter, or a field of a struct parameter, changes the function's copy only. A pointer parameter points into the caller's memory, and what is written through it is seen there; only a `*mut` pointer takes writes ([2.5](#25-pointer-types)).

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

func moved(p: Point, dx: i32) -> Point {
  p.x += dx                       // the function's own copy
  return p
}

func move(p: *mut Point, dx: i32) {
  p.x += dx                       // the caller's memory
}

data spot: *mut Point = mut (1, 2)

test "a value is copied, a pointer is shared" {
  let a = Point(1, 2)
  let b = moved(a, 10)
  assert a.x == 1
  assert b.x == 11
  move(spot, 10)
  assert spot.x == 11
}
```

<!-- spec:end -->

Parameter names must be unique within the parameter list, and field names within the result type: `parameter 'a' is declared twice`, `result 'r' is declared twice`. A parameter can have the name of a global, a function, an import or a `data` block of the module, which it hides in the body, for `f(x)` and `x.f()` alike ([4.9](#49-method-call-syntax)). A parameter cannot have the name of a `def` in the module or of a `def` declared earlier in the same test. This also holds for parameters of [nested functions](#nested-functions). Each is an error at the name (`'k' is already declared: a parameter cannot reuse the name of a def`), in a generic function too, where it is reported once, with the declarations, whether or not anything calls it. So is a comptime function parameter ([8.6](#86-comptime-function-parameters)), which the body calls by its name: `comptime less: (u32, u32) -> bool` beside a `def less` is that error. (A comptime value parameter's is `comptime parameter 'n' has the name of a def declared in this module`, [8.7](#87-comptime-value-parameters).) The parameter names an import writes are no variables, and are not checked.

<!-- spec:begin compile -->

```ents
def limit = 10
def k = 3

func f() -> (base: u32, twice: u32) {
  base = limit
  twice = limit * 2
}
func g(k: u32) -> u32 => k
func h(comptime T: type, k: T) -> T => k

test "a def in a test" {
  def z = 4
  func inner(z: u32) -> u32 => z
  assert inner(9) == 9
}

def less = 1
func lt(a: u32, b: u32) -> bool => a < b
func pick(comptime less: (u32, u32) -> bool, a: u32, b: u32) -> u32 => if less(a, b) { a } else { b }
func never(comptime less: (u32, u32) -> bool, a: u32) -> u32 => a
func use() -> u32 => pick(lt, 1, 2)
```

```errors
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
'less' is already declared: a parameter cannot reuse the name of a def (first declared at 17:5)
'less' is already declared: a parameter cannot reuse the name of a def (first declared at 17:5)
'z' is already declared: a parameter cannot reuse the name of a def (first declared at 12:7)
```

<!-- spec:end -->

**Returning.** An expression body gives the value of its expression. A function with no result can use a bare `return`, return a call that gives nothing, or let its block end. Giving it a value is an error (`cannot assign int(1) to ()`).

A block with unnamed results must return a value on every path that leaves the function. A bare `return` is then an error. A path that traps or loops forever needs no return. A conditional return leaves a path past it. A complete `if` chain whose branches all return leaves none. The [same rules](#33-variables) determine which paths reach a read.

<!-- spec:begin compile -->

```ents
func sign(x: i32) -> i32 {
  if x < 0 {
    return -1
  } elif x > 0 {
    return 1
  } else {
    return 0
  }
}

func steps(n: u64) -> u32 {
  let count: u32 = 0
  loop {
    return count when n == 1
    n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
    count += 1
  }
}

func pick(c: bool) -> u32 => if c { 1 } else { 2 }

test "every path returns" {
  assert sign(-5) == -1
  assert sign(0) == 0
  assert steps(6) == 8
  assert steps(1) == 0
  assert pick(false) == 2
}
```

A function with no result can have the call of another as its body, or return it:

```ents
global total: u32 = 0

func add(x: u32) { total += x }
func add_twice(x: u32) => add(x * 2)
func add_odd(x: u32) => if x % 2 == 1 { add(x) }
func add_if(c: bool, x: u32) {
  return add(x) when c
}

test "nothing is nothing" {
  add_twice(1)
  add_odd(3)
  add_odd(4)
  add_if(true, 5)
  add_if(false, 7)
  assert total == 10
}
```

```ents
func one() -> u32 { 1 }
func two(c: bool) -> u32 {
  if c { return 2 }
}
func three() -> u32 {
  while true { return 3 }
}
func four() -> u32 { return }
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
a block body returns with 'return x'; for a single expression write '=> x'
a block body returns with 'return x'; for a single expression write '=> x'
return needs a value: the function returns u32
```

<!-- spec:end -->

**Named results.** In a block each named result is a local, unassigned at entry. It needs a name of its own, distinct from the parameters, other locals and any `def`. A bare `return` and the closing brace each read all the results in signature order. The compiler checks every reachable read, including these implicit ones. A `return value` supplies the answer directly and leaves the result locals alone. An expression body introduces no result locals.

At either kind of return the compiler puts the values on the WebAssembly stack, runs the deferred calls, then returns those values. A defer cannot supply a missing result or change the captured answer. Named results use ordinary locals and `local.get` instructions. Even a plain pointer or a generic `T` can be a result because it needs no default.

<!-- spec:begin compile -->

```ents
func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}

func identity(comptime T: type, value: T) -> (answer: T) {
  answer = value
}

func select(a: *u8, b: *u8, first: bool) -> (p: *u8) {
  return a when first
  p = b
}

func divide(n: u32, d: u32) -> (q: u32, r: u32) {
  return (0, n) when d == 0
  (q, r) = (n / d, n % d)
}

global seen: u32 = 0
func snapshot(early: bool) -> (answer: u32) {
  answer = 3
  func change() {
    answer += 1
    seen = answer
  }
  defer change()
  return when early
  answer = 5
}

test "the signature decides what the caller receives" {
  assert sum(&[1, 2, 3]) == 6
  let p = "ok".ptr
  assert identity(select(p, p, false)).* == 'o'
  assert divide(17, 5).r == 2 && divide(17, 0).r == 17
  assert snapshot(true) == 3 && seen == 4
  assert snapshot(false) == 5 && seen == 6
}
```

```ents
func missing(c: bool) -> (total: u32) {
  if c { total = 1 }
}

func bare(c: bool) -> (q: u32, r: u32) {
  q = 1
  return when c
  r = 2
}

func trailing() -> (x: u32) { 42 }
```

```errors
'total' may be unassigned here: assign it on every path before returning
'r' may be unassigned here: assign it on every path before returning
'x' may be unassigned here: assign it on every path before returning
```

<!-- spec:end -->

**Returning tuples.** Both `return (a, b)` and `return (q: a, r: b)` give the two fields. A literal with names supplies fields by name ([2.8](#struct-constructors)), including in a branch of an `if`. Otherwise several results are filled by position, whatever the value's own fields are called. One result that is a struct is that struct, as a variable of its type is: a function `-> ((p: u8, q: u8))` returns no `(x: u8, y: u8)` (`cannot assign (x: u8, y: u8) to (p: u8, q: u8)`). The same rules apply to an expression body. In `swapped` below, `split`'s first field goes to `lo` and its second to `hi`.

<!-- spec:begin compile -->

```ents
func split(n: u32) -> (hi: u32, lo: u32) => (n >> 16, n & 0xffff)
func halves(n: u16) -> (hi: u64, lo: f64) => (n >> 8, (n & 0xff) to f64)
func swapped(n: u32) -> (lo: u32, hi: u32) => split(n <<< 16)
func plain(n: u32) -> (u32, u32) => split(n)
func picked(c: bool, n: u32) -> (lo: u32, hi: u32) {
  return if c { split(n) } else { (hi: 1, lo: 2) }
}

func total(xs: []u32) -> (sum: u32) {
  sum = 0
  for x in xs { sum += x }
}

func pair(comptime n: u32, p: *u8) -> (p: *u8, n: u32) => (p:, n:)
func wrap(x: u32) -> (x: u64) => x
func maybe(p: *u8, c: bool) -> ?*u8 => if c { p } else { none }

test "returning a tuple" {
  let (hi:, lo:) = split(0x12345678)
  assert hi == 0x1234 && lo == 0x5678
  let (wide, ratio) = halves(0x1234)
  assert wide == 0x12 && ratio == 52.0
  assert swapped(0x12345678).lo == 0x5678
  let (a, b) = plain(0x12345678)
  assert a == 0x1234 && b == 0x5678
  assert picked(false, 0).hi == 1
  assert total(&[1, 2, 3]) == 6
  let bytes = "hi"
  let r = pair(2, bytes.ptr)
  assert r.p.* == 104 && r.n == 2
  assert wrap(3) == 3
  assert maybe(bytes.ptr, false) == none
}
```

```ents
func unknown() -> (x: u32, y: u32) => (x, 2)
```

```errors
unknown identifier 'x'
```

<!-- spec:end -->

**A function has a name.** A `func(x: i32) -> i32 => x + 1` without one, at module level or exported (`export "inc" func(...)`), is `a function needs a name: func name(x: T) -> R => ...`, a nested one `a function declared in a function body needs a name: func name(x: T) -> R => ...` ([Nested Functions](#nested-functions)), and one in a test `a function declared in a test needs a name`. An import item can leave the name out ([7.1](#71-imports)). A function's name starts with a lower-case letter: a capitalised name is a type's, and only a generic type is declared with one ([8.5](#85-generic-types)), and a primitive type's name is no function's either (`'u32' is a primitive type's name: a function cannot take it`, [Explicit Casts](#explicit-casts)).

<!-- spec:begin compile -->

```ents
func(x: i32) -> i32 => x + 1
export "inc" func(x: i32) -> i32 => x + 1
func Area(w: u32) -> u32 => w * w
func pick(a: u32, a: u32) -> (r: u32, r: u32) => (a, a)
func half() -> (a: u32, u32) => (1, 2)
```

```errors
a function needs a name: func name(x: T) -> R => ...
a function needs a name: func name(x: T) -> R => ...
a function's name starts with a lower-case letter: 'Area' is a type's name (a generic type is declared as func Area(comptime T: type) -> type => ...)
parameter 'a' is declared twice
result 'r' is declared twice
name every result or none: this result has no name, and another has one
```

<!-- spec:end -->

A parameter without a name takes its argument, which nothing reads:

<!-- spec:begin compile -->

```ents
func second(u32, n: u32) -> u32 => n
func ignore i32 -> i32 => 0

test "a parameter without a name is passed and not read" {
  assert second(1, 2) == 2
  assert ignore(5) == 0
}
```

<!-- spec:end -->

A function that takes a type as a parameter, `func larger(comptime T: ord, a: T, b: T) -> T`, is generic: see [8. Generics](#8-generics).

#### One Function per Name

<!-- spec:begin compile -->

A name of the module is one function: there is no overloading. A second function of a name already declared is an error, reported at the second, whatever its parameters are:

```ents
func hash(k: u32) -> u32 => k * 0x45d9f3b
func hash(k: u64) -> u32 => hash((k ^ (k >> 32)) to u32)
```

```errors
'hash' is already declared
```

Functions that do one thing for several types take a name each, and a generic that needs such a function for its type parameter is given it as a comptime function parameter ([8.6](#86-comptime-function-parameters)), as the sets and maps of the library are given `hash` and `eq` ([13.7](#137-set-and-map-hashing)):

```ents
func hash_u32(k: u32) -> u32 => k * 0x45d9f3b
func hash_u64(k: u64) -> u32 => hash_u32((k ^ (k >> 32)) to u32)

export func a(n: u32, wide: u64) -> u32 => hash_u32(n) ^ hash_u64(wide)

test "each type has its own function" {
  assert a(1, 1) == 0
}
```

Nothing else shares a name either. A global, `def`, `data` or import has its name to itself in its module, and a function cannot take the name of one, nor can a function or an import declared in a `test`:

```ents
global count: u32 = 0
global count: u64 = 0
def size = 4
func size() -> u32 => 4
```

```errors
'count' is already declared
'size' is already declared
```

A function or a global of another source module imported twice under one name is that one again, not a second declaration. A generic function's name is unique in its module too ([8.1](#81-compile-time-parameters)). A function declared in a `test` block is a nested function of the test, which takes no name of the module ([Declarations in a Test](#124-declarations-in-a-test)). And a function declared with the name of a builtin (`min`, `max`, `abs`, ...) takes the builtin's place in its module ([10. Builtin Functions](#10-builtin-functions)).

<!-- spec:end -->

#### Calling Conventions

A call names the function and gives its arguments in parentheses, by position: the first argument goes to the first parameter, and so on. Each argument is evaluated once, left to right, before the call. A call of a function with several results is one value. For `divmod` that is the struct `(q: u32, r: u32)`, which passes for the tuple `(u32, u32)`, its names dropped, though the tuple is no such struct ([2.1](#21-unified-value-model)). A call is used in one of these ways: bind its parts (`let (q, r) = divmod(17, 5)`, or by name `let (q:, r:) = ...`), keep it whole (`let d = divmod(9, 4)`, then `d.q`), or take one part (`divmod(7, 2).r`). It is not spread over the parameters of another call. Passed whole, it is one argument: a function returning `(lo: Pt, hi: Pt)` passes its call where a `Box = (lo: Pt, hi: Pt)` is wanted, `area(bounds(pts))`.

<!-- spec:begin compile -->

```ents
global trace: u32 = 0

func note(d: u32) -> u32 {
  trace = trace * 10 + d
  return d
}

func three(a: u32, b: u32, c: u32) -> u32 => a * 100 + b * 10 + c
func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)

test "arguments are evaluated left to right" {
  assert three(note(1), note(2), note(3)) == 123
  assert trace == 123
}

test "several results are one value" {
  let (q, r) = divmod(17, 5)
  let d = divmod(9, 4)
  assert q * 10 + r == 32
  assert d.q * 10 + d.r == 21
  assert divmod(7, 2).r == 1
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

A call names none of the parameters, also a call of a builtin (only a constructor's arguments can have names, [2.8](#struct-constructors)), and gives each one argument:

```ents
func sub(a: i32, b: i32) -> i32 => a - b
func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)

func f() -> i32 => sub(b: 1, a: 2)
func g(x: f64) -> f64 => sqrt(v: x)
func h() -> u32 => three(divmod(7, 2))
func three(a: u32, b: u32) -> u32 => a + b
```

```errors
'sub' takes positional arguments
'sqrt' takes positional arguments
'three' expected 2 arguments, got 1
argument 1: cannot assign (q: u32, r: u32) to u32
```

```ents
func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)
func count(s: []u8, c: u8) -> u32 {
  let n: u32 = 0
  for b in s {
    if b == c { n += 1 }
  }
  return n
}
func half(t: (u32, u32)) -> u32 {
  let d: (q: u32, r: u32) = t
  return d.q
}
func one() -> ((q: u32, r: u32)) {
  q = 1
  return (1, 2)
}

func g(s: []u8) -> bool => count(s, 'a').n > 0
```

```errors
cannot assign (u32, u32) to (q: u32, r: u32)
unknown identifier 'q'
no field 'n' on type u32
```

<!-- spec:end -->

Any function can also be called as a method of its first argument: `xs.total()` is `total(xs)` ([4.9](#49-method-call-syntax)).

#### Nested Functions

A function can be declared inside a function body, as a statement: a *nested function*. It is written as any function is, with a block or an arrow body, and it reads and assigns the variables of the function around it. It is called only where its name is seen, and it is never a value: nothing stores it, returns it or passes it, at run time or for a comptime function parameter ([8.6](#86-comptime-function-parameters)). In WebAssembly it is a function of the module that takes the variables it uses as extra parameters and gives back the ones it assigns as extra results; every call of it is a direct `call`.

<!-- spec:begin compile -->

```ents
// How many elements of xs are over limit
export func count_over(xs: []u32, limit: u32) -> u32 {
  let n: u32 = 0
  func note(x: u32) {
    if x > limit { n += 1 }      // reads limit, assigns n
  }
  for x in xs {
    note(x)
  }
  return n
}

test "a nested function reads and writes its function's variables" {
  assert count_over(&[1, 5, 2, 7], 2) == 2
  assert count_over(&[9], 10) == 0
}
```

The module is the one with `note` written at module level, taking `limit` and `n` and giving `n` back:

```ents same-wasm
export func count_over(xs: []u32, limit: u32) -> u32 {
  let n: u32 = 0
  for x in xs {
    n = note(x, limit, n)
  }
  return n
}

func note(x: u32, limit: u32, n: u32) -> u32 {
  if x > limit { n += 1 }
  return n
}

test "a nested function reads and writes its function's variables" {
  assert count_over(&[1, 5, 2, 7], 2) == 2
  assert count_over(&[9], 10) == 0
}
```

<!-- spec:end -->

**Where one stands.** `func` is a statement in any block of a module function's body or a test's: the body itself, a branch of an `if` or an `if let`, a loop body. A nested function declares no function: a `func` in its body is `a nested function cannot declare a function: declare 'inner' before 'outer', in the function around it` (`in the test around it` in a test), and is declared all the same. A function declared in a loop body is one function, as a `let` there is one variable: it is not made again on each pass. An arrow body holds no statement, so no function. A `func` statement has no value: as the last statement of a block it gives `()`, and a body that must return a value cannot end with one. A nested function has every form a function has (a block or an arrow body), and needs a name; it cannot be generic, and it cannot be exported. After any of these errors the function is still declared, so that its calls say nothing more:

<!-- spec:begin compile -->

```ents
func f(n: u32) -> u32 {
  func(x: u32) -> u32 => x + 1
  func pick(comptime T: type, a: T) -> T => a
  func Box(comptime T: type) -> type => (v: T)
  for i in n {
    func stop() { break }
  }
  func outer() -> u32 {
    func inner() -> u32 => 1
    return inner()
  }
  return outer()
}
```

```errors
a function declared in a function body needs a name
a generic function is declared at module level, not inside a function
a generic type is declared at module level, not inside a function
cannot break out of a nested function
a nested function cannot declare a function: declare 'inner' before 'outer', in the function around it
```

<!-- spec:end -->

In a test the two generic messages say `not inside a test`, wherever in the test the function is.

**Where it is seen.** A nested function is seen from its declaration to the end of its block, with the blocks inside that block. So it calls itself, and the nested functions declared before it, in its block or in a block around it; the statements after it call it. Code before it does not see it: neither the statements before it nor the nested functions declared before it, so two nested functions cannot call each other (mutually recursive functions are declared at module level, where functions call each other in any order). After its block its name is not seen. A `let` is different: it is seen to the end of its function ([3.3](#33-variables)), since it is a variable, which holds a value after its block. But a nested function's name is its own in the whole function that declares it, as a `let`'s is: no variable of that function and no other nested function of it, declared before or after it, in its block or another, has that name.

<!-- spec:begin compile -->

```ents
export func width(n: u32) -> u32 {
  func count(k: u32) -> u32 => if k < 10 { 1 } else { 1 + count(k / 10) }   // calls itself
  func padded(k: u32) -> u32 => max(count(k), 2)                         // calls the one before it
  return padded(n)
}

test "a nested function calls itself and those before it" {
  assert width(7) == 2
  assert width(12345) == 5
}
```

```ents
export func parity(n: u32) -> bool {
  func even(k: u32) -> bool => if k == 0 { true } else { odd(k - 1) }   // odd is declared after even
  func odd(k: u32) -> bool => if k == 0 { false } else { even(k - 1) }
  return even(n)
}

func f(n: u32) -> u32 {
  let a = twice(n)                       // not seen yet: before its declaration
  func twice(x: u32) -> u32 => x * 2
  let b = twice(n)                       // seen
  if n > 3 {
    func half(x: u32) -> u32 => x / 2
  }
  return half(a + b)                     // its block has ended
}
```

```errors
'odd' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it
'twice' is used before its declaration
'half' is seen only in the block it is declared in
```

<!-- spec:end -->

These two messages are given in place of `unknown identifier` where the function (or test) being checked declares a nested function of the name: the first where the use is in the block of a nested function of the name (or a block inside it), before its declaration, the second otherwise.

**Its name** is new where it is declared: not the name of a function, generic function, global, `def`, `data` block or import of the module, nor of a variable or nested function seen there (in a test, the `def`s, `data` and imports the test and its groups declare, and their functions, count as the module's); and, in its own function, nothing else takes it, a loop variable included. Where the earlier of the two is a variable seen at the nested function, the message names what that is, as below; otherwise it is `a nested function's name is its own in the whole function that declares it` (`... the whole test ...` in a test), said at the later of the two declarations. A builtin's name replaces the builtin where the function is seen, with the warning `'max' replaces the builtin max in the body of 'f'` ([10](#10-builtin-functions)).

<!-- spec:begin compile -->

```ents
global total: u32 = 0
func size() -> u32 => 4

func f(n: u32) -> u32 {
  func total() -> u32 => 1
  func size() -> u32 => 2
  func n() -> u32 => 3
  for i in 3 {
    func keep() { }
  }
  for i in 3 {
    func keep() { }
  }
  return 0
}
```

```errors
a nested function cannot reuse the name of a global
a nested function cannot reuse the name of a function of the module
a nested function cannot reuse the name of a parameter
a nested function's name is its own in the whole function that declares it
```

```ents
func g() -> u32 {
  for i in 3 {
    func step() { }
  }
  for step in 3 { }
  if true {
    func tick() { }
  }
  let tick: u32 = 4
  return tick
}
```

```errors
'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it
'tick' is already declared in 'g': a nested function's name is its own in the whole function that declares it
```

<!-- spec:end -->

A nested function refused its name leaves the name with what had it, as if it were not there: a later declaration of the name in its function is told what it is told without it, with the place of the name's first declaration.

<!-- spec:begin compile -->

```ents
global total: u32 = 0

func h() -> u32 {
  if true { func total() -> u32 => 1 }
  for total in 2 { }
  let total: u32 = 1
  return total
}
```

```errors
'total' is already declared: a nested function cannot reuse the name of a global (first declared at 1:8)
'total' is already declared: a loop variable cannot reuse the name of a global (first declared at 1:8)
'total' is already declared in this scope (first declared at 1:8)
```

<!-- spec:end -->

Its own parameters and variables take no name of a variable it could use (below), nor of a nested function seen where it is declared, so in its body every name means one thing. They can have the name of a global, a function, an import or a `data` block of the module, which they hide there, as a module function's parameters can. A parameter cannot have a def's name ([3.4](#34-functions)): a `def` of the module, or one its test declares before it, also for a function at the top of a test that uses the test's variables. A name the function around it declares after it, a variable or a nested function, is not seen at the nested function, so its own parameters and variables may have that name.

<!-- spec:begin compile -->

```ents
func f(x: u32) -> u32 {
  func g(x: u32) -> u32 => x + 1
  return g(x)
}
```

```errors
a parameter of a nested function cannot reuse the name of a parameter
```

```ents
def k = 3

func f(a: u32) -> u32 {
  func g(k: u32) -> u32 => k + 1
  func h(x: u32) -> (k: u32) => x
  return g(a) + h(a)
}

test "a def of the test" {
  def d = 7
  let z: u32 = 1
  func top(d: u32) -> u32 => d + z
  assert top(1) == 2
}
```

```errors
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'd' is already declared: a parameter cannot reuse the name of a def (first declared at 10:7)
```

<!-- spec:end -->

(A result says `a result of a nested function cannot ...`.)

**What it uses.** A nested function sees what the function around it sees where it is declared: the names of the module, the parameters, the `let`s declared before it in its block and the blocks around it, the variables of the loops and `if let`s around it, and the nested functions declared before it. A variable declared after it is not seen in it, even where it is called after that variable is declared. Globals, `def`s and `data` are the module's, and it uses them as any function does: they are not captured.

<!-- spec:begin compile -->

```ents
func f() -> u32 {
  func early() -> u32 => late
  let late: u32 = 5
  return early()
}
```

```errors
'late' is declared after 'early': a nested function uses only the variables declared before it
```

```ents
func g() -> u32 {
  let a: u32 = 1
  func one() -> u32 => a
  let b: u32 = 2                         // after one, before two
  func two() -> u32 => b + one()
  return two()
}

test "each sees the variables declared before it" {
  assert g() == 3
}
```

<!-- spec:end -->

What it *captures*, and which of those it *writes*, is worked out where it is declared, from the names in its body:

- it captures each variable it sees (above) that its body names (as an operand, an argument, a receiver, a callee, the root of an assignment's target, a name in a pattern that is assigned, or the name of a shorthand argument `f(x:)`; a member after `.` and a label `(a: v)` name nothing);
- it writes those of them its body assigns: as a name in a pattern that is assigned ([4.5](#assigning-several-variables)), or as the root of a target that assigns its root. A target assigns its root where every step from the root is a field or a tuple element of a struct or tuple held by value, an index of a fixed array held by value, or the `ptr` or `len` of a slice: `x = v`, `x += v`, `p.x = v`, `b.arr[1] = v`, `a[1][0] = v` (for `a: [2][2]u32`), `s.len = n`. A step through memory (`.*`, a type view such as `.u32`, a range, an index of a slice, a many-pointer or what a pointer points to, a field of what a pointer points to) writes memory, and the target only reads the variable: `q.x = v` for `q: *mut Point`, `q.* = v`, `s[i] = v`;
- and it captures and writes, besides, what each nested function its body calls, or calls as a method, captures and writes. Those are declared before it, so what they capture is known where it is declared, and a call of itself adds nothing.

A struct, a tuple, a fixed array, a slice or a wide integer is captured as a whole, its parts all, whatever part the body uses.

<!-- spec:begin compile -->

```ents
func tally(xs: []u32) -> (total: u32) {
  total = 0
  func add(x: u32) { total += x }
  func add_twice(x: u32) {             // captures and writes total, through add
    add(x)
    add(x)
  }
  for x in xs { add_twice(x) }
}

test "a nested function calls an earlier one" {
  assert tally(&[1, 2, 3]) == 12
}
```

```ents
// How many steps bring n down to 0, halving it when even and taking 1 when odd
export func steps(n: u32) -> u32 {
  let count: u32 = 0
  func step(k: u32) {                    // captures and writes count
    return when k == 0
    count += 1
    if k % 2 == 0 { step(k / 2) } else { step(k - 1) }
  }
  func tens(k: u32) -> u32 => k * 10     // names no variable: captures nothing
  step(n)
  count = tens(count) / 10
  return count
}

test "a recursive nested function writes its function's variable" {
  assert steps(6) == 4                   // 6, 3, 2, 1, 0
  assert steps(0) == 0
}
```

The module is the one with each of them written at module level, `step` taking `count` and giving it back, and `tens` taking nothing more:

```ents same-wasm
// How many steps bring n down to 0, halving it when even and taking 1 when odd
export func steps(n: u32) -> u32 {
  let count: u32 = 0
  count = step(n, count)
  count = tens(count) / 10
  return count
}

func step(k: u32, count: u32) -> u32 {
  return count when k == 0
  count += 1
  if k % 2 == 0 { count = step(k / 2, count) } else { count = step(k - 1, count) }
  return count
}

func tens(k: u32) -> u32 => k * 10

test "a recursive nested function writes its function's variable" {
  assert steps(6) == 4
  assert steps(0) == 0
}
```

<!-- spec:end -->

**The variables are shared.** A nested function reads a captured variable as it is when it reads it, and what it assigns is the variable's value from then on, in the function around it too: by reference, as if its body stood where it is called. The order is exact: a call's receiver and arguments are evaluated left to right, then its captures are read, then it is called, and the variables it writes are assigned before the expression goes on. So `n + bump()` reads `n` before `bump` changes it, and `bump() + n` after; `n += bump()` is `n = n + bump()`, which reads `n` first ([4.5](#45-assignment-and-compound-assignment)). An argument is a copy as always: in `f(n)`, where `f` also assigns `n`, its parameter keeps the value `n` had at the call. In `rest[drop_one()] ?? 99`, `rest` is read before `drop_one` runs ([Evaluation Order](#evaluation-order)).

<!-- spec:begin compile -->

```ents
func order() -> u32 {
  let n: u32 = 1
  func bump() -> u32 {
    n += 1
    return n
  }
  func show(a: u32) -> u32 => a * 100 + n
  return show(bump()) * 10 + n           // bump() makes n 2 before show reads it: 202 * 10 + 2
}

func lost() -> u32 {
  let n: u32 = 1
  func bump() -> u32 {
    n += 5
    return 10
  }
  n += bump()                            // n = n + bump(): n is read first, as 1
  return n
}

func kept() -> u32 {
  let n: u32 = 1
  func bump() -> u32 {
    n += 5
    return 10
  }
  n = bump() + n                         // bump() first, then n, which is 6
  return n
}

test "a nested function shares its function's variables" {
  assert order() == 2022
  assert lost() == 11
  assert kept() == 16
}
```

A parameter of the function around it is a variable like any other, and so are the variables of loops and `if let`s, which a nested function reads; a loop's variables are read-only in it too ([Loop Variables](#loop-variables)). A struct is captured as its fields, and a write through its fields or an array in it writes it. A pointer is the value captured: writing through it writes memory.

```ents
type Point = (x: i32, y: i32)

data cells = [7:u32, 8, 9]

// 0, 3, 6 and 9: every third index below n
func thirds(n: u32) -> (count: u32) {
  count = 0
  let i: u32 = 0
  func skip() { i += 3 }                 // assigns the function's variable
  while i < n {
    count += 1
    skip()
  }
}

func scaled(i: u32, k: u32) -> u32 {
  if let v = cells[i] {
    func times(m: u32) -> u32 => v * m
    return times(k)
  }
  return 0
}

func walk(steps: u32) -> (p: Point) {
  p = Point(0, 0)
  func step() {
    p.x += 1                             // p is captured as its two fields
    p.y -= 1
  }
  for _ in steps { step() }
}

type Box = (arr: [3]u32, k: u32)

func poked() -> u32 {
  let b = Box([1, 2, 3], 4)
  let a: [2][2]u32 = [[1, 2], [3, 4]]
  func poke() {
    b.arr[1] = 9                         // a field, then an index: a write of b
    a[1][0] = 7                          // two indexes: a write of a
  }
  poke()
  return b.arr[1] * 10 + a[1][0]
}

test "loop variables, if let bindings and structs" {
  assert thirds(10) == 4
  assert scaled(1, 3) == 24
  assert scaled(5, 3) == 0
  assert walk(3).x == 3
  assert walk(3).y == -3
  assert poked() == 97
}
```

```ents
data words = [3:u32, 1, 4]
data tail = [1:u32, 4]

// The first element of rest, read before drop_one changes rest
export func first_of_old(k: u32) -> u32 {
  let rest: []u32 = words
  func drop_one() -> u32 {
    rest = tail
    return k
  }
  return rest[drop_one()] ?? 99
}

test "the object of a checked index is read before its index" {
  assert first_of_old(0) == 3
  assert first_of_old(2) == 4
}
```

<!-- spec:end -->

A variable it assigns counts as assigned wherever the function is named: a comparison does not narrow the variable where the code it narrows, or the condition it comes from, calls the function, calls it as a method or gives it ([Ranged Integers](#ranged-integers)). In `if i < 4 && far()`, `far` runs after the comparison. A call of a function does not assign that function's own variables, so a recursive call leaves the caller's parameters narrowed. A comparison whose region holds a nested function's declaration (the branch it is declared in, or the rest of a block after a guard) narrows the variables in its body, since it is called only there; where that region assigns the variable after the declaration, or the nested function or one declared in the region assigns it, the narrowing is taken away. A loop count it assigns is still read once, before the loop.

<!-- spec:begin compile -->

```ents
data buf = [1:u32, 2, 3, 4]

func at(i: u32) -> u32 {
  func far() { i = 100 }
  if i < 4 {
    far()                                // assigns i: i is not known to be below 4 here
    return buf[i]
  }
  return 0
}

func at_and(i: u32) -> u32 {
  func far() -> bool {
    i = 100000
    return true
  }
  if i < 4 && far() {                    // far runs after the comparison
    return buf[i]
  }
  return 0
}

func at_guard(i: u32) -> u32 {
  func far() -> bool {
    i = 100000
    return false
  }
  if i >= 4 || far() { return 0 }
  return buf[i]                          // the guard's condition is part of the region
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
```

```ents
data buf = [1:u32, 2, 3, 4]

// The sum of buf from index 0 on
func total() -> u32 {
  func from(i: u32) -> u32 {
    if i < 4 {
      return buf[i] + from(i + 1)        // from's own i: the call does not assign it
    }
    i = 0
    return 0
  }
  return from(0)
}

func at(i: u32) -> u32 {
  if i < 4 {
    func get() -> u32 => buf[i]          // i is below 4 wherever get can run
    return get()
  }
  return 0
}

func after(i: u32) -> u32 {
  return 0 when i >= 4
  func get() -> u32 => buf[i]            // declared after the guard: so is every call
  return get()
}

test "narrowing reaches into nested functions" {
  assert total() == 10
  assert at(2) == 3
  assert at(9) == 0
  assert after(3) == 4
}
```

```ents
data buf = [1:u32, 2, 3, 4]

func at(i: u32) -> u32 {
  if i < 4 {
    func get() -> u32 => buf[i]
    func far() { i = 100 }               // declared in the region: the region assigns i
    far()
    return get()
  }
  return 0
}

func later(i: u32) -> u32 {
  if i >= 4 { return 0 }
  func get() -> u32 => buf[i]
  i = 100000                             // after the declaration, before the call
  return get()
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??'
runtime index on *[4]u32 requires 'if let' or '??'
```

```ents
func passes(n: u32) -> (runs: u32) {
  runs = 0
  func stop() { n = 0 }
  for _ in n {
    runs += 1
    stop()                               // the count was read once, before the loop
  }
}

test "a loop's count is read once" {
  assert passes(3) == 3
}
```

<!-- spec:end -->

**In WebAssembly.** A nested function is a function of the module. The nested functions of a function follow it, in source order: for `a` declaring `b` and then `c`, the order is `a`, `b`, `c`. Its parameters are its own and then, for each variable it captures, the variable's registers (a struct one for each field, a slice its pointer and length), in the order the function around it declares those variables (parameters, then the variables of its body). Its results are its own and then the registers of the variables it writes, in the same order. A call passes the variables after the arguments and assigns those written back from the results, last first. Where the call stands in the middle of an expression and writes a variable, that sequence is a `block` whose value is the call's own results. A nested function that captures nothing is exactly the function written at module level. The registers of the variables it captures count toward the 1000 a wasm function takes as parameters, and those of the variables it writes toward the 1000 it gives back ([2.12](#212-limits)). As every WAT name, the name the compiler gives it (`$order.bump`, its function's name, a `.` and its own) does not reach the `.wasm` file.

```wat
(func $order (result i32)
  (local $n i32)
  (local.set $n (i32.const 1))
  (i32.add
    (i32.mul
      (call $order.show
        (block (result i32) (call $order.bump (local.get $n)) (local.set $n))
        (local.get $n))
      (i32.const 10))
    (local.get $n)))
(func $order.bump (param $n i32) (result i32 i32)
  (local.set $n (i32.add (local.get $n) (i32.const 1)))
  (local.get $n) (local.get $n))
(func $order.show (param $a i32) (param $n i32) (result i32)
  (i32.add (i32.mul (local.get $a) (i32.const 100)) (local.get $n)))
```

`$order.bump` gives back `n` after its own result; the call in `show(bump())` is a `block` because its value is used, and the one in `note(x)` above is not, since it is a statement.

<!-- spec:begin compile -->

```ents
// The number of ways to climb n steps one or two at a time, and how many calls finding them took
export func climbs(n: u32) -> (ways: u32, calls: u32) {
  ways = 0
  calls = 0
  func walk(left: u32) {
    calls += 1
    if left == 0 {
      ways += 1
      return
    }
    walk(left - 1)
    if left >= 2 { walk(left - 2) }
  }
  walk(n)
  return (ways, calls)
}

test "a recursive nested function" {
  let (ways, calls) = climbs(4)
  assert ways == 5
  assert calls == 12
}
```

```ents same-wasm
// The number of ways to climb n steps one or two at a time, and how many calls finding them took
export func climbs(n: u32) -> (ways: u32, calls: u32) {
  ways = 0
  calls = 0
  (ways, calls) = walk(n, ways, calls)
  return (ways, calls)
}

func walk(left: u32, ways: u32, calls: u32) -> (u32, u32) {
  calls += 1
  if left == 0 {
    ways += 1
    return (ways, calls)
  }
  (ways, calls) = walk(left - 1, ways, calls)
  if left >= 2 { (ways, calls) = walk(left - 2, ways, calls) }
  return (ways, calls)
}

test "a recursive nested function" {
  let (ways, calls) = climbs(4)
  assert ways == 5
  assert calls == 12
}
```

```ents
export func area(w: u32, h: u32) -> u32 {
  func double(x: u32) -> u32 => x * 2
  return w.double() * h                  // a nested function is called as a method too
}
```

```ents same-wasm
export func area(w: u32, h: u32) -> u32 {
  return double(w) * h
}
func double(x: u32) -> u32 => x * 2
```

```ents
export func a() -> u32 {
  func b() -> u32 => 1
  func c() -> u32 => b() + 1
  return b() + c()
}
```

```ents same-wasm
export func a() -> u32 {
  return b() + c()
}
func b() -> u32 => 1
func c() -> u32 => b() + 1
```

<!-- spec:end -->

**What it cannot do.** `return` leaves the nested function, not the function around it, and runs its own deferred calls; its value is checked against the nested function's own results. `break` and `continue` cannot leave it, by name or not (`cannot break out of a nested function`, `cannot continue out of a nested function`): its loops and dos are its own. A `defer` in it belongs to it. At `return v`, the function computes `v`, runs its deferred calls and then reads the captured variables it writes. Those variables go back after its own results. A function with no result also gives back its writes after the deferred calls run, whether it ends with a bare `return` or reaches the end of its block. So what a deferred call of an earlier nested function writes to a captured variable is never lost.

<!-- spec:begin compile -->

```ents
func later() -> u32 {
  let n: u32 = 0
  func bump() { n += 10 }
  func work() -> u32 {
    defer bump()                         // runs when work returns; n is given back after it
    n += 1
    return n                             // the value, 1, is computed before bump runs
  }
  let r = work()
  return r * 100 + n                     // 1 * 100 + 11
}

test "a deferred assignment in a nested function reaches its function" {
  assert later() == 111
}
```

<!-- spec:end -->

A nested function is not a value: its name stands only as the callee of a call or as the method of a method call. So it is never stored, returned, compared or passed, and it cannot outlive its function. Anywhere else its name is an error, and given for a comptime function parameter it is the error of [8.6](#86-comptime-function-parameters):

<!-- spec:begin compile -->

```ents
func apply(f: (u32) -> u32, x: u32) -> u32 => x
func twice(comptime f: (u32) -> u32, x: u32) -> u32 => f(f(x))

func f(x: u32) -> u32 {
  func inc(y: u32) -> u32 => y + 1
  let g = inc
  return apply(inc, x) + twice(inc, x)
}
```

```errors
'inc' is a nested function: it can only be called
'inc' is a nested function: it can only be called
argument 1 of 'twice' must be a function declared at module level: 'inc' is declared in a function
```

<!-- spec:end -->

There is no lambda, and no other syntax for a function written in place. Each of these is a syntax error whose message says what to write instead:

<!-- spec:begin compile -->

```ents
func f(xs: []u32, n: u32) -> u32 => xs.count(|x| x > n)
```

```errors
there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name
```

```ents
func f(xs: []u32, n: u32) -> u32 => xs.count((x) => x > n)
```

```errors
there are no lambdas
```

```ents
func f(n: u32) -> u32 {
  fn twice(x: u32) -> u32 { x * 2 }
  return twice(n)
}
```

```errors
a function is declared with func: func name(x: T) -> R { ... }
```

```ents
func f(xs: []u32, n: u32) -> u32 => xs.count(func(x: u32) -> bool => x > n)
```

```errors
a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name
```

```ents
func f(n: u32) -> u32 {
  export func twice(x: u32) -> u32 => x * 2
  return twice(n)
}
```

```errors
export is written at module level: a function declared in a body cannot be exported
```

```ents
func first(xs: []u32) -> u32 {
  for x in xs {
    return x
  }
  return 0

func second(xs: []u32) -> u32 => xs[1] ?? 0
```

```errors
Expected "}": the body that starts at line 1 does not end before this declaration
```

<!-- spec:end -->

(`count` need not exist: a syntax error stops the file before any name is looked up.) Exactly, where the first syntax error is at the position `pos`, these rules are tried in this order, and every other syntax error keeps the parser's list of what it expected:

0. `pos` is at the end of the input (nothing but whitespace after it), or at the first character of a line that starts with one of the keywords `func`, `export`, `import`, `global`, `type`, `def`, `data`, `memory`, `enum` or `test`; and a line at or before `pos` starts, at its first character, with the whole word `func` or `export` inside a `{` that is not closed before that line (braces counted outside comments and string literals). The error is then reported at the first such line, as `Expected "}": the body that starts at line L does not end before this declaration`, where L is the line of the outermost `{` open there. A body left open would otherwise take in the functions after it as nested ones, and the error would stand at the end of the file.
1. `fn` (the whole word) stands on the line, at or before `pos`, as the first token of the line, right after `{`, `;`, `(` or `,`, and is followed by `(` or by whitespace, a name and `(`, in a file that declares no function named `fn` (`func fn(`, where `fn(x)` is a call): `a function is declared with func`.
2. Where `"=>"` is not among what was expected there: at `||`, or at a `|` that begins a parameter list closed by `|`, one or more names, each with an optional `: Type`, separated by commas (the regular expression `^\|\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?(\s*,\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?)*\s*\|` on the text from `pos`): `there are no lambdas`. 
3. At `=>`: where an `if`, `elif`, `else`, `while`, `for` or `loop` before it, in the same parentheses, brackets and braces and after the last `=>` there, has no block yet: `the body of an if, elif, else or loop is a block: write { ... } in place of => ...`. Otherwise, right after `)` or after a name, whitespace between allowed: `there are no lambdas`.
4. At a `>` right after a `-` (the `>` of `->`, where the `-` was read as a minus: `(x: u32) -> u32 => ...`): `there are no lambdas`.
5. At the keyword `func`, where an expression was wanted: `a function is not a value`.
6. At the keyword `export` followed by a function (`func`, with or without a quoted export name before it), where `"}"` is among what was expected (inside a body or a test): `export is written at module level`. An `export` before anything else there keeps the parser's list.

Between rule 0 and rule 1, the mistakes another language makes are each said at the place they are about: a function without a body at the end of its signature, as the next line or the end of the file is where the parser stops ([3.4](#34-functions)), `let mut` ([3.3](#33-variables)), a capitalised name or a keyword where a name is declared ([1.2](#12-identifiers), [1.4](#14-reserved-keywords)), `*p` ([2.5](#25-pointer-types)) and `let &a` ([Element Addresses and Writes](#element-addresses-and-writes)).

A function declared in a `test`'s block, and one at the top of a test that uses the test's variables, is a nested function of the test ([12.4](#124-declarations-in-a-test)). In a generic, each instance has its own nested functions ([8.4](#84-instances)).

#### Function Types and Pointers

A function type is written `(A, B) -> R`: the parameter types in parentheses, `->`, the result. One parameter needs no parentheses (`i32 -> i32`), `-> ()` is no result, and names are allowed (`(x: i32) -> (r: i32)`). `->` groups to the right: `i32 -> i32 -> i32` is `i32 -> (i32 -> i32)`. A type operator written before a parameter takes the whole function type instead: `[]u8 -> ()` is a slice of functions, `[](u8 -> ())`, and `*u8 -> u32` a pointer to a function. So write the parameters of a function type in parentheses, `([]u8) -> ()`.

A function is given to another function at compile time, for a comptime function parameter: each function given makes a copy of the callee that calls it directly ([8.6](#86-comptime-function-parameters)).

<!-- spec:begin compile -->

```ents
func twice(comptime f: (u32) -> u32, x: u32) -> u32 => f(f(x))
func inc(x: u32) -> u32 => x + 1
func dbl(x: u32) -> u32 => x * 2

test "a function given at compile time" {
  assert twice(inc, 5) == 7
  assert twice(dbl, 5) == 20
}
```

<!-- spec:end -->

> **No function values at run time.** A function has no run-time value: no variable, parameter, global, field or memory holds one, and nothing calls through one (an indirect call). They are not planned ([#167](https://github.com/creationix/encantis/issues/167)): a function is given at compile time instead, for a comptime function parameter ([8.6](#86-comptime-function-parameters)). Calling a variable or a parameter of a function type is an error, and so is casting or comparing a function's name. A function's name is a value nowhere else either: given for a parameter that is not `comptime`, stored in a variable, a global or a field (also as a part of a literal, `(run: inc, n: 1)` or `[inc]`, or as the value of an `if`), cast (even to a function type, `inc as F`), returned, taken back out of a literal (`((inc, 0), 0).0.0`), or written as a statement of its own, it is `'inc' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter`. (`defer inc` is `defer takes a call: defer f(x)` as well, [Defer](#defer).) A function type written for a global, a parameter or a field compiles to an `i32` that nothing can call. A function type can be given for a `comptime T: type`, `tick((u32) -> u32)`, but nothing can be done with a value of that `T`: in the instance, calling one is an error, and `sizeof` of a function type, or of a type that holds one, is `cannot take sizeof of func(u32) -> u32: a function has no run-time value yet`. A nested function is never a value: its name anywhere but as a callee or a method is `'inc' is a nested function: it can only be called` ([Nested Functions](#nested-functions)), and for a comptime function parameter it is refused too ([8.6](#86-comptime-function-parameters)).

<!-- spec:begin compile -->

```ents
func inc(x: i32) -> i32 => x + 1
func dec(x: i32) -> i32 => x - 1

func apply(f: (i32) -> i32, x: i32) -> i32 => f(x)
func address() -> u32 => inc as u32
func same() -> bool => inc == dec
func given(x: i32) -> i32 => apply(inc, x)
func held() -> i32 {
  let g = dec
  let h = (run: inc, n: 1)
  let fs = [inc]
  return 0
}
type F = (i32) -> i32
func again(c: bool) -> i32 {
  let k = inc as F
  let j = if c { inc } else { dec }
  return 0
}
func bound(s: []i32) -> i32 {
  let n = if let inc = s[0] { inc } else { 0 }  // the branch's own inc: no error
  return n
}
func part() -> i32 {
  let k = (inc, 0).0
  let deeper = ((inc, 0), 0).0.0
  return 0
}
func dropped() { inc }                          // not even to be dropped
type Handler = (run: (i32) -> i32, n: u32)
func size() -> u32 => sizeof(Handler)
```

```errors
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (i32) -> i32), can be called
cannot cast func(x: i32) -> i32 to u32: 'inc' is a function, which has no run-time value yet
'==' cannot be applied to func(x: i32) -> i32 and func(x: i32) -> i32: 'inc' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
'dec' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
cannot cast func(x: i32) -> i32 to F: 'inc' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
'dec' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
'inc' is a function, which has no run-time value yet
cannot take sizeof of Handler: it holds a func(i32) -> i32, and a function has no run-time value yet
```

<!-- spec:end -->

### 3.5 Inlining

`inline func` declares an inline function: each call of it compiles to its body, put in where the call is, with no `call`. It is for a hot path that would otherwise copy a function's body by hand. The cost is the body's bytes at every call, where an ordinary function has them once.

- **A call, compiled in place.** An inline function is checked once, where it is declared, as any function is: an error in its body is said there, whatever calls it, and each call of it is checked as a call. Compiled, a call is the body with no `call`, and nothing else differs.
- **Arguments.** Each argument is evaluated once, in order, into the local of its parameter, as for a call: an argument is never evaluated twice or not at all, and the body sees only its parameters and the module's names, never the caller's variables.
- **Results.** A `return` ends the body put in, with its value. The body's last statement, and an `=>` body, give their value where they stand. Any other `return` leaves a `block` around the body, with the function's results: `(block $__inline_f_N (result …) …)` and a `br` to it.
- **One expression.** A call put in is one expression of its results, as a call is: the arguments set, the body's statements and its values. Where nothing branches out of it, that grouping is no instruction: the output has the instructions side by side, as the same code written by hand has, and no `block`. A `block` is there only for a `return` before the end.
- **Control flow.** Named results, `defer`, `do` and `break`, and loops work in the body as in any function. A `break` or `continue` in the body goes to a loop or `do` of the body: the caller's are not seen there, as from any function. One thing can differ from a call: in an assignment of several parts, `(a, b) = (x, f())`, where a later part traps or leaves (a `return` or a `break` in a value), whether the parts before it are already assigned is not fixed ([4.5](#45-assignment-and-compound-assignment)), and putting `f` in can change which of them are, since the compiler then sees that `f` reads none of them and assigns each part as it is computed.
- **Generics, methods, functions given.** An inline generic is checked once, as generics are ([8.3](#83-requirements)), and a call of one is the body of its instance put in ([8.4](#84-instances)): whether its type arguments are written or inferred, and with value parameters and comptime function parameters. A method call `x.f(a)` of an inline `f`, and a call in an instance of an inline function given for a comptime function parameter, are put in the same way. An inline function or generic another module exports is put in at the calls of the module that imports it ([8.8](#88-generics-across-modules)).
- **No recursion.** An inline function that calls itself, directly or through other inline functions, of its module or another, is refused where it is declared: `inline 'f' calls itself through 'g'`. This is decided from the calls as they are compiled: a call of a generic is a call of its instance, and a call of a comptime function parameter is a call of the function that instance was given, the one of the module that declares it, however it was given (written, or carried by an argument's type). So an inline function given to an inline function that calls that parameter calls it, and one given to a parameter nothing calls does not. A generic is also refused for the inline functions it names, so one nothing instantiates is refused too. An inline function may call ordinary functions, and they may call it.
- **What is emitted.** An inline function emits no function: its calls hold its body, and an instance that is only put in emits nothing either. `export inline func` exports a function, since the host calls one, and calls inside the module are still put in. An inline function nothing calls emits nothing at all: no function, no function declared in its body, none of its literals in the data, and no instance of a generic that only its body calls.
- **Where.** An inline function is declared at module level. `inline` on a function in a body is `an inline function is declared at module level, not inside a function`, and on one in a test `…, not inside a test`.

In the output, the parameters and variables of the body are locals of the caller, named after the function, the variable and the call (`$__clamp_x_175`, with the call's place in the source), so that two calls never share one. They are declared with the caller's own, where a `let` written at the call would be, so that the locals of a type lie together as they would by hand. The release build ([Tools](#tools)) optimizes the caller with the body in it, as it optimizes any code there; binaryen takes no body back out into a function of its own.

<!-- spec:begin compile -->

```ents
// x, kept between lo and hi
inline func clamp(x: i32, lo: i32, hi: i32) -> i32 {
  return lo when x < lo
  return hi when x > hi
  return x
}

func level(raw: i32) -> i32 => clamp(raw / 4, 0, 255)

test "a call of an inline function is its body" {
  assert level(-8) == 0
  assert level(400) == 100
  assert level(2000) == 255
}
```

```wat
(func $level (param $raw i32) (result i32)
  (local $__clamp_x_175 i32)
  (local $__clamp_lo_175 i32)
  (local $__clamp_hi_175 i32)
  ;; the call put in, a block that a return before the last leaves
  (block $__inline_clamp_175 (result i32)
    ;; each argument into its parameter's local
    (local.set $__clamp_x_175 (i32.div_s (local.get $raw) (i32.const 4)))
    (local.set $__clamp_lo_175 (i32.const 0))
    (local.set $__clamp_hi_175 (i32.const 255))
    (if (i32.lt_s (local.get $__clamp_x_175) (local.get $__clamp_lo_175))
      (then (local.get $__clamp_lo_175) (br $__inline_clamp_175)))
    (if (i32.gt_s (local.get $__clamp_x_175) (local.get $__clamp_hi_175))
      (then (local.get $__clamp_hi_175) (br $__inline_clamp_175)))
    (local.get $__clamp_x_175)
  )
)
```

<!-- spec:end -->

A call of an inline function, a generic one included, compiles to the wasm of its body written out where the call is, each parameter a `let` of its argument:

<!-- spec:begin compile -->

```ents
global total: u32 = 0

inline func square(x: i32) -> i32 => x * x
inline func add(n: u32) { total += n }
inline func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
inline func twice(comptime f: (u32) -> u32, x: u32) -> u32 => f(f(x))
inline func inc(n: u32) -> u32 => n + 1
inline func times(comptime k: u32, x: u32) -> u32 => x * k

export func f(a: i32) -> i32 {
  return square(a + 1)
}
export func g(a: u32, b: u32) {
  add(a)
  add(b * 2)
}
export func h(x: u32, y: u32) -> u32 {
  return larger(x, y)
}
export func k(x: f64) -> f64 {
  return larger(f64, x, 0.0)
}
export func m(y: u32) -> u32 {
  return twice(inc, y)
}
export func t(y: u32) -> u32 {
  return y.times(3)
}
```

```ents same-wasm
global total: u32 = 0

export func f(a: i32) -> i32 {
  let x = a + 1
  return x * x
}
export func g(a: u32, b: u32) {
  let n = a
  total += n
  let n2 = b * 2
  total += n2
}
export func h(x: u32, y: u32) -> u32 {
  let a = x
  let b = y
  return if a > b { a } else { b }
}
export func k(x: f64) -> f64 {
  let a = x
  let b = 0.0
  return if a > b { a } else { b }
}
export func m(y: u32) -> u32 {
  let x = y
  let n = x
  let n2 = n + 1
  return n2 + 1
}
export func t(y: u32) -> u32 {
  let x = y
  return x * 3
}
```

An inline function that calls itself would be put in without end, and is refused; one in a body is too:

```ents
inline func countdown(n: u32) -> u32 => if n == 0 { 0 } else { countdown(n - 1) }
inline func even(n: u32) -> bool => if n == 0 { true } else { odd(n - 1) }
inline func odd(n: u32) -> bool => if n == 0 { false } else { even(n - 1) }

func outer(x: u32) -> u32 {
  inline func helper(y: u32) -> u32 => y + 1
  return helper(x)
}
```

```errors
an inline function is declared at module level, not inside a function
inline 'countdown' calls itself
inline 'even' calls itself through 'odd'
```

<!-- spec:end -->

Inline functions that call inline functions are put in one inside another, at most 100 deep, and one function takes in at most 10000 bodies in all ([2.12](#212-limits)).

An inline function differs from a `def`, which is a constant, and from an ordinary function, which is called:

| | `def` | `func` | `inline func` |
|---|---|---|---|
| What it is | a constant: one value | a function: parameters and a body | a function: parameters and a body |
| Checked | at each use, in the type the use wants | once, as any function | once, as any function |
| Arguments | none | each evaluated once | each evaluated once |
| Locals and control flow | no | yes | yes |
| In the output | its value, at each use | a function, called with `call` | its body, at each call |

A value known when the program is compiled is a `def`; anything that computes from arguments is a function, and an inline one where a call costs more than the bytes of its body at each call.

---

## 4. Expressions & Operators

An expression computes a value. Its forms are:

- a literal ([1.5](#15-literals)), and the name of a variable, a parameter, a global, a `def` or a `data` block;
- a call `f(a, b)` ([3.4](#34-functions)), a struct constructor `Point(1, 2)` ([2.8](#struct-constructors)), a tuple `(a, b)` or `(x: 1, y: 2)` ([2.7](#27-tuple-types));
- an `if` that gives a value ([5.1](#51-conditionals)), which stands wherever a name could: `x + if c { 1 } else { 2 }`;
- `sizeof(T)`, the size of a type in bytes, a `u32` constant ([10.4](#104-sizes));
- a conversion (`x as T`, `x to T`, `x asbits T` or `x within T`) and an annotation `x: T` ([2.10](#210-type-conversions));
- the operators of this chapter, and the postfix forms: a member `x.f`, an index `x[i]`, a range `x[a..b]`, a call and a method call `x.f(a)` ([4.4](#44-unary-operators)).

Assignment is a statement, not an expression: `x = v` gives no value ([4.5](#45-assignment-and-compound-assignment)).

#### Precedence

From the loosest binding to the tightest:

| Operators | Grouping | Note |
|-----------|----------|------|
| `??` | does not chain | the left side is a postfix expression ([The `??` Operator](#the--operator)) |
| `\|\|` | left to right | |
| `&&` | left to right | |
| `!` (prefix) | | negates a whole comparison: `!x > 3` is `!(x > 3)` |
| `==` `!=` `<` `>` `<=` `>=` | left to right | `a < b < c` compares the bool `a < b` with `c`, an error |
| `\|` | left to right | |
| `^` | left to right | |
| `&` | left to right | |
| `<<` `>>` `<<<` `>>>` | left to right | |
| `+` `-` | left to right | |
| `*` `/` `%` | left to right | |
| `-` `~` `&` `mut` (prefix) | right to left: `-~x` is `-(~x)` | |
| `x as T`, `x to T`, `x asbits T`, `x within T`, `x: T` | one per operand | an operand takes one cast or one annotation: `1 as u8 as u16`, `0.1:f32 as f64` and `x as u16:u32` are syntax errors (`a value takes one conversion: write the first in parentheses, (1 as u8) as u16`); write `(1 as u8) as u16`, `(0.1:f32) as f64` |
| `.f` `.0` `.*` `.u32` `[i]` `[a..b]` `(args)` (postfix) | left to right | |

Where this differs from C:

- The bitwise operators bind tighter than the comparisons: `x & 1 == 0` is `(x & 1) == 0`.
- `!` binds looser than a comparison and than `&`, `|` and `^`, and takes a bool: `!a == b` is `!(a == b)`, and `!a & b` is `!(a & b)`; write `(!a) & b` for the other. It binds tighter than `&&` and `||`: `!a && b` is `(!a) && b`.
- A cast binds tighter than every prefix operator. For a name or a parenthesized expression, `-x as i32` is `-(x as i32)` and `-(x + 1) as i32` is `-((x + 1) as i32)`. Likewise `&p[1] as [*]u8` is `&(p[1] as [*]u8)`. Write `(&p[1]) as [*]u8` for the address cast.
- `??` binds loosest of all: `xs[i] ?? 0 == 0` is `xs[i] ?? (0 == 0)`; write `(xs[i] ?? 0) == 0`.
- A minus directly before a number literal where an operand starts is part of the number ([Integer Literals](#integer-literals)). Both `-128:i8` and `-1 as u32` give one constant, -128 and 4294967295 respectively.

A braced `if` is one operand, ended by its closing brace, so an operator after it applies to its value: `x + if c { 1 } else { 10 } * 2` is `x + (if c { 1 } else { 10 }) * 2`.

<!-- spec:begin compile -->

```ents
func even(x: u32) -> bool => x & 1 == 0           // (x & 1) == 0
func small(x: u32) -> bool => !x > 3              // !(x > 3)
func shift() -> u32 => 1 << 2 + 3                 // 1 << 5
func either(a: bool, b: bool, c: bool) -> bool => a || b && c
func nand(a: bool, b: bool) -> bool => !a & b            // !(a & b)
func flip(x: u32) -> i32 => -x as i32             // -(x as i32)
func step(c: bool, x: u32) -> u32 => x + if c { 1 } else { 10 }
func twice(c: bool, x: u32) -> u32 => x + if c { 1:u32 } else { 10 } * 2   // x + (if ...) * 2

test "precedence" {
  assert even(6) && !even(7)
  assert small(2) && !small(4)
  assert shift() == 32
  assert either(true, false, false)
  assert nand(false, false) && !nand(true, true)
  assert flip(5) == -5
  assert step(false, 5) == 15
  assert twice(false, 5) == 25
}
```

```ents
func between(a: u32, b: u32, c: u32) -> bool => a < b < c
```

```errors
'<' cannot be applied to bool: cast it to an integer first
```

<!-- spec:end -->

#### Evaluation Order

An expression is evaluated left to right, and each of its parts exactly once: the left operand of an operator before the right one, whatever the precedence of the operators around them, and the arguments of a call in the order written (the receiver of a method call first, [4.9](#49-method-call-syntax), and the named fields of a constructor in the order written too, [2.8](#struct-constructors)). Every operand is computed before its operator applies. Only these evaluate a part when it is needed and not otherwise: `&&` and `||` their right side, `??` its fallback, and `if` the branch it takes. An assignment computes the address of its target first, then the value, then stores it ([4.5](#45-assignment-and-compound-assignment)). The object of an index or a range is evaluated before the index and the bounds, also in `xs[i] ?? d`, `if let v = xs[i]` and `&xs[i]`, and both are evaluated where the index is out of range too: `(&next()[n]) != none` calls `next` whatever `n` is. A nested function's captured variables are read after its arguments, and those it assigns are assigned back before the expression goes on ([Nested Functions](#nested-functions)).

<!-- spec:begin compile -->

```ents
data trail = mut [0:u32; 8]
global count: u32 = 0

func note(v: u32) -> u32 {
  trail[count & 7] = v
  count += 1
  return v
}
func pair(a: u32, b: u32) -> u32 => a * 10 + b
func seen() -> u32 => trail[0] * 1000 + trail[1] * 100 + trail[2] * 10 + trail[3]

test "operands and arguments are evaluated left to right, once" {
  assert note(1) + note(2) * pair(note(3), note(4)) == 69    // 1 + 2 * 34
  assert seen() == 1234                                       // in the order written
  assert !(note(0) == 1 && note(9) == 9)                      // note(9) is not called
  assert count == 5
}
```

<!-- spec:end -->

A trailing comma is accepted after the last element of an array literal (`[1, 2,]`), and the last variant of an enum. Anywhere else it is a syntax error: in the arguments of a call or a constructor, a tuple, a parameter list, a struct type's fields and a pattern.

### 4.1 Arithmetic Operators

| Operator | Description | Types |
|----------|-------------|-------|
| `+` | addition | numbers |
| `-` | subtraction | numbers |
| `*` | multiplication | numbers |
| `/` | division | numbers |
| `%` | remainder | integers |

The operands agree by [3.3](#33-variables). A sum of two `u8`s wraps as a `u8` before it widens. Write `a:u32 + b` for a `u32` sum. A literal takes the other operand’s type. With `x: u8`, `x + 1` is a `u8` and `x + 300` is an error. Literals alone give exact results, so `0xFFFFFFFF + 1` is 4294967296, while `0xFFFFFFFF:u32 + 1` is an error, as 4294967296 is no `u32` ([below](#constants-do-not-wrap)). A `bool` takes no arithmetic. A pointer takes `+` and `-` of an integer ([4.6](#46-pointer-operations)).

**Integers wrap when the program runs.** `+`, `-` and `*` on integers never trap: the result is reduced to the width of its type, in two's complement, as wasm's `i32.add` and `i64.mul` do. An `i8`, `u8`, `i16` or `u16` is computed in an `i32` and brought back to its width after each operation ([2.2](#22-primitive-types)): with `a: u8` of 200 and `b: i8` of 100, `a + 100` is 44 and `b + 100` is -56. Negation is `0 - x`, so it is allowed on an unsigned type and wraps too: `-x` with `x: u32` of 1 is 4294967295.

**Division.** `/` and `%` are signed or unsigned as the operands' type is (`i32.div_s` or `i32.div_u`, `i32.rem_s` or `i32.rem_u`). Integer division truncates toward zero, and the remainder has the sign of the dividend: `-7 / 2` is -3, `-7 % 2` is -1, `7 % -2` is 1. These trap ([9.7](#97-traps)):

- an integer `/` or `%` by zero;
- an `i32` or `i64` `/` of its most negative value by -1, whose quotient does not fit (`%` of the same is 0).

An `i8` or `i16` is divided in 32 bits, so `x / -1` with `x: i8` of -128 does not trap: it is 128, wrapped back to -128. (`-128:i8 / -1` is a constant, and 128 is no `i8`: an error.) A divisor of literal type must exclude zero, including for floats and compound assignments. With `def zero = 0`, both `x / zero` and `x /= 0` are errors. In `1 / 0` both operands are integer literals, even when the result is given to an `f64`. A concrete zero such as `0:u32` or a typed `def` follows the same rule as a variable holding zero, and so does a [comptime value parameter](#inside-the-function), which is a typed literal in the instance: `x / n` with `n = 0` is `x / (0:u32)`. Integer division or remainder by that value traps when executed. A quotient of two constants is otherwise checked as any constant is: where an `i32` is wanted, `-2147483648 / -1` is `cannot assign int(2147483648) to i32`, not a trap (as an `i64` it is 2147483648), and `-2147483648 % -1` is 0. Where the value has to be a constant (a `def`, a global's initializer, a length or a bound), a division by zero is an error: `def value must be a compile-time constant`, `array length divides by zero`, `range bound divides by zero` (`u32#(4 / 0)`) and `repeat count divides by zero` (`[0:u8; 4 / 0]`).

**Floats** follow IEEE 754 at run time. A division by a variable holding zero can give infinity or NaN. `%` takes integers only. WebAssembly does not say which bits a NaN that is computed has, neither its sign nor its payload. Of constants the compiler gives the canonical one, `0x7fc00000` or `0x7ff8000000000000`, so that a program is one module whichever machine compiles it, and `asbits` of it is that number. One that is written by its bits, `(0x7fa00001:u32) asbits f32`, keeps them, and negation, `abs` and `copysign` change only the sign.

**Wide integers** (`u128` and up) take `+`, `-` and `*`, which wrap as any integer does. **Not implemented** on them: `/` and `%` (`'/' on u128 is not supported yet`).

<!-- spec:begin compile -->

```ents
func add8(a: u8, b: u8) -> u8 => a + b
func neg(x: u32) -> u32 => -x
func quot(a: i32, b: i32) -> i32 => a / b
func rem(a: i32, b: i32) -> i32 => a % b
func half(n: u32) -> u32 => n / 2
func ratio(a: f64, b: f64) -> f64 => a / b

test "integers wrap, division truncates toward zero" {
  assert add8(200, 100) == 44
  assert neg(1) == 0xFFFFFFFF
  assert quot(-7, 2) == -3
  assert rem(-7, 2) == -1
  assert rem(7, -2) == 1
  assert rem(-2147483648, -1) == 0
  assert half(0xFFFFFFFF) == 0x7FFFFFFF        // unsigned division
  assert ratio(1.0, 0.0) > 1.0e308             // infinity
  let nan = ratio(0.0, 0.0)
  assert nan != nan
}
```

```ents
func mixed(a: i32, b: u64) -> u64 => a + b
func both(a: bool, b: bool) -> bool => a + b
func frac(x: f64) -> f64 => x % 1.0
```

```errors
mismatched operands for '+': i32 and u64 (write a cast, as in x as T)
'+' cannot be applied to bool: cast it to an integer first
'%' needs integer operands, not f64
```

```ents
def zero = 0

func a(x: u32) -> u32 => x / 0
func b(x: u32) -> u32 => x % zero
func c(x: i32) -> i32 {
  let y = x
  y /= 0
  return y
}
func part(comptime n: u32, x: u32) -> u32 => x / n
func d(x: u32) -> u32 => part(0, x)              // x / (0:u32): it traps
def nil = 0:u32
func e(x: u32) -> u32 => x / (0:u32)
func g(x: u32) -> u32 => x % nil
func h() -> i32 => 1 / 0
func half() -> f64 => 1 / 0                     // an integer division, too
func inf() -> f64 => 1.0 / 0.0
```

```errors
integer '/' by zero: it always traps
integer '%' by zero: it always traps
integer '/=' by zero: it always traps
integer '/' by zero: it always traps
integer '/' by zero: it always traps
divisor of '/' may be zero
```

<!-- spec:end -->

#### Constants Do Not Wrap

Where every operand is an integer constant, each operation is computed exactly, and what it gives has to be a value of its type (#692). `200:u8 + 100` is an error, `300 does not fit u8`, and so is `200:u8 + 100 - 50`, whose first step doesn't fit. A constant is a literal, typed or not, a `def`, `sizeof(T)`, the `.len` of a fixed array however the array is reached (`p.len`, `p.*.len`, `room.items.len`, `make().len`), a comptime value parameter in an [instance](#inside-the-function), or what an operation or a cast makes of constants. Float constants round, as float arithmetic does when the program runs: `3.4e38:f32 * 2.0` is infinity.

It is the same wherever the expression is written (a body, a length, a range bound, a `def`, a global's initializer, `data`, an instance), so an expression is the same number everywhere. It also doesn't matter whether that code ever runs. `n - 1` in a generic is refused in an instance where `n` is 0, also in the `else` of `if n == 0`: an instance is checked as the function written by hand for its number.

| Operation on constants | Is an error where |
|---|---|
| `+`, `-`, `*` | the sum, difference or product doesn't fit: `0:u32 - 1` |
| `<<` | a bit is lost: `~0:u64 << 8`, `1:i32 << 31`. The mask is `~0xff:u64` |
| `<<`, `>>`, `<<<`, `>>>` | the count is below 0 or not below the width of the value: `1:u32 << (32:u32)` ([4.2](#42-bitwise-operators)) |
| `-x` | `x` is unsigned and not 0, `-(5:u8)`, or the most negative value of its type, `-(-128:i8)` |
| `abs(x)`, `x / -1` | `x` is the most negative value of its type: `abs(-128:i8)`, `-128:i8 / -1` |
| `%`, `&`, `\|`, `^`, `~`, `min`, `max` | never: what they give is in the type |

The types are those the operands have anyway. `sizeof(T)` and the `.len` of a fixed array are `u32`s, so `sizeof(u8) - 2`, and `p.len - 1` with `p: *[0]u8`, are errors; `(p.len as i32) - 1` is -1. A wide integer is checked as any other: `0:u128 - 1` is an error. Constants with no type are exact, with no type to fit on the way: `200 + 100 - 50` is 250 ([Comptime Literal Promotion](#comptime-literal-promotion)).

Arithmetic with a value that's only known when the program runs wraps. A variable is such a value, also one that starts as a constant: after `let a: u8 = 200`, `a + 100` is 44. So is the target of a compound assignment, so `a += 100` wraps. (Its right side is an expression of its own: `a += 200:u8 + 100` is an error.)

To wrap on purpose, write a cast: `300 as u8` is 44 and `-1 as u32` is 4294967295. Where a step doesn't fit, compute it in a wider type and cast the result: `(0x9E3779B1:u64 * 31) to u32`. The error gives the number it wraps to. In a generic, where each instance has another, it says which instance it is, and how to compute the number where one form is right for all of them.

<!-- spec:begin compile -->

```ents
def golden = (0x9E3779B1:u64 * 31) to u32        // wraps, and says so
def high = ~0xff:u64
data empty: *[0]u8 = []

func later(a: u8) -> u8 => a + 100               // at run time: wraps
func last(p: *[0]u8) -> i32 => (p.len as i32) - 1
func dropped(comptime n: u32) -> u32 => (0xff:u32 & (~0:u32 >> n)) << n

test "wrapping is written" {
  assert golden == 683129967
  assert later(200) == 44
  let a: u8 = 200
  assert a + 100 == 44
  a += 100
  assert a == 44
  assert last(empty) == -1
  assert high == 0xffffffffffffff00
  assert dropped(28) == 0xf0000000 && dropped(4) == 0xff0
  assert 300 as u8 == 44 && 200:u8 + 55 == 255
  assert -128:i8 % -1 == 0 && ~5:u8 == 250
}
```

```ents
def big = 200:u8 + 100
data table = [200:u8 + 100 - 50]
global top: i32 = 1:i32 << 31

func length(p: *[(200:u8) + 100]u8) {}
func lost() -> u64 => ~0:u64 << 8
func under(p: *[0]u8) -> u32 => p.len - 1
func negated() -> u8 => -(5:u8)
func positive() -> i8 => abs(-128:i8)
func quotient() -> i8 => -128:i8 / -1
func huge() -> u128 => 0:u128 - 1
func added(a: u8) -> u8 {
  a += 200:u8 + 100
  return a
}
func before(comptime n: u32) -> u32 => if n == 0 { 0 } else { n - 1 }
func zero() -> u32 => before(0)
```

```errors
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
2147483648 does not fit i32: a constant does not wrap. To wrap, write -2147483648:i32
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
4722366482869645213440 does not fit u64: a constant does not wrap. To drop the bits past it, write 0xffffffffffffff00:u64
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
-5 does not fit u8: a constant does not wrap. To wrap, write 251:u8
128 does not fit i8: a constant does not wrap. To wrap, write -128:i8
128 does not fit i8: a constant does not wrap
-1 does not fit u128: a constant does not wrap. To wrap, write 340282366920938463463374607431768211455:u128
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in before(n = 0)
```

<!-- spec:end -->

Code that should compile for every number, 0 too, is written so that no step goes below 0, as with any constant: `before` can compute `max(n, 1) - 1`.

### 4.2 Bitwise Operators

| Operator | Description | Types |
|----------|-------------|-------|
| `&` | bitwise AND | integers, bools |
| `\|` | bitwise OR | integers, bools |
| `^` | bitwise XOR | integers, bools |
| `<<` | shift left | integers |
| `>>` | shift right | integers |
| `<<<` | rotate left | integers |
| `>>>` | rotate right | integers |

`&`, `|` and `^` take two integers, which agree as the operands of arithmetic do ([4.1](#41-arithmetic-operators)), or two bools; on bools they evaluate both sides, where `&&` and `||` may skip the right one. A float is no operand (`'&' needs integer operands, not f64`). `>>` keeps the sign of a signed value (`i32.shr_s`) and shifts zeros into an unsigned one (`i32.shr_u`).

`~x` of a typed value inverts its bits, in its type: `~b` with `b: u8` of 0 is 255. `~` of a constant is exact, the number `-x - 1`: `~0` is -1 and `~7` is -8, values of a signed type (`let m = ~0` is the `i32` -1) and of no unsigned one (`let m: u32 = ~0` is `cannot assign int(-1) to u32`). With `x: u32`, `x & ~7` is an error. Write `x & ~7:u32` to complement the typed literal.

**A shift has its value's type; its count only has to be an integer**, as in C, Rust and Zig (decided by the owner on 2026-12-13, #465). The count can be any integer type: it doesn't have to match the value. A constant count, typed or not, must be at least 0 and below the value's width. Of a count known only when the program runs, the low bits are used: the count modulo the width the value is shifted in, which is 32 bits for a value of 32 bits or fewer and the value's own width otherwise. So with a variable `n: u32` of 32, `x << n` on a `u32` is `x`, and on a `u8` too, while with an `n` of 8 it is 0 on a `u8`. Which type a shift is done in, and the type of its result:

| Value | Count | The shift is done in | Result |
|-------|-------|----------------------|--------|
| any integer | a constant | the value's type, by a count that is below its width | the value's type |
| `u8`, `i8`, `u16`, `i16` | known when the program runs | 32 bits, by the count modulo 32, then cut to the value's width | the value's type |
| 32 bits or wider | known when the program runs | the value's width, by the count modulo it | the value's type |
| a literal | concrete | `i32` | `i32` |
| a literal | a literal | exact integer arithmetic on each combination of values | a literal type |

So on a `u8`, `x << n` is a `u8` whatever the type of `n`, `v << h` with `v: u16` and `h: u64` a `u16`, and `1 << n` with a `n` known at run time is an `i32` shift, whatever it is given to: write `1:u32 << n` for a `u32` one. `x = x << n` and `x <<= n` are one shift, which keeps `x`'s type ([4.5](#45-assignment-and-compound-assignment)). A shift in a wider type widens the value first: `(b as u32) << n`. The paragraphs below give the details.

A constant count is a literal, typed or not, a `def`, `sizeof(T)`, the `.len` of a fixed array, a comptime value parameter in an instance, or what is computed of these. `x >> (32:u32)` and `1:u32 << -1:i32` are errors, as `x >> 32` is, wherever they are written: in a body, a length, a `def`, data, a compound assignment or a rotation. Every value a literal count may have is checked, on each branch. In a generic, a count that no number makes right is an error where it is declared, as `1:u32 << (n + 32)` is; one that some number makes right is an error in an instance where it isn't, as `1:u32 << n` is for an `n` of 32. A value of a type parameter is shifted by a constant below the width of every type of its class.

A typed constant that is shifted left loses no bits: `~0:u64 << 8` is an error ([4.1](#constants-do-not-wrap)). A shift of two literal types has no machine width, even when a branch decides the value at run time. Both `1 >> 32` and `(if p {1} else {1}) >> 32` give zero. A rotation requires a width, so a literal left operand defaults to `i32`.

<!-- spec:begin compile -->

```ents
func by(x: u32, n: u32) -> u32 => x >> n
func bit(comptime n: u32) -> u32 => 1:u32 << n
func top(x: u32) -> u32 => x >> (31:u32)       // OK: 31 is below 32
func wide() -> u128 => 1 << 70
func choice(p: bool) -> u128 => (if p { 1 } else { 2 }) << 70
func both() -> u32 => 60 >> 34                 // OK: 0, a shift of constants is exact

test "a count known when the program runs uses the low bits" {
  assert by(7, 32) == 7
  assert bit(31) == 0x80000000 && top(0x80000000) == 1
  assert wide() == 1:u128 << 70 && choice(false) == 1:u128 << 71
  assert both() == 0 && (1 >> 127).abs() == 0
}
```

```ents
def three = 35:u32
func bit(comptime n: u32) -> u32 => 1:u32 << n
func never(comptime n: u32) -> u32 => 1:u32 << (n + 32)
func past(x: u32) -> u32 => x >> 32
func typed(x: u32) -> u32 => x >> (32:u32)
func back(x: u32) -> u32 => x << (-1:i32)
func length(x: u32, p: *[8]u8) -> u32 => x >> (p.*.len * 4)
func byte(x: u8) -> u8 => x << 8
func spin(x: u32) -> u32 => x <<< 32
func stored(x: u32) -> u32 {
  let y = x
  y <<= three
  return y
}
func over() -> u32 => bit(32)
```

```errors
shift count is at least 32 for every number it can be given, which is not below the width of u32, 32 bits
shift count 32 is not below the width of u32, 32 bits
shift count 32 is not below the width of u32, 32 bits
shift count -1 is negative
shift count 32 is not below the width of u32, 32 bits
shift count 8 is not below the width of u8, 8 bits
shift count 32 is not below the width of u32, 32 bits
shift count 35 is not below the width of u32, 32 bits
shift count 32 is not below the width of u32, 32 bits, in bit(n = 32)
```

<!-- spec:end -->

A literal value shifted by a concrete count takes its default type, whatever it is then given to: `let m = 1 << n` is an `i32` shift for any integer `n`, as `let m = 1` is an `i32`, and `5000000000 << n` needs a type such as `5000000000:i64 << n`. `let w: u32 = 1 << n` is `cannot assign i32 to u32`, and `x | 1 << i` with `x` a `u64` is `mismatched operands for '|': i32 and u64 (write a cast, as in x as T)`. Write the value's type: `1:u32 << n`, `x | 1:u64 << i`, `x & ((1:i64 << n) - 1)`. So it is for a count that is a typed constant: `1 << (8:u32)` is an `i32` shift. No count is part of the type, at any depth: `(1 << n) << m` is an `i32` for a `u64` `m`, and a literal count is checked against that type: `(1 << n) << 40` is `shift count 40 is not below the width of i32, 32 bits`. A shift of typed constants is a constant all the same, and bounds what it is used with as any typed constant does: `x & (1:u32 << (2:u32))` is a `u32#5`, which indexes eight elements.

A rotation is always within the value's own width, whatever the count's type. For example, `x <<< 1` on a `u8` moves its top bit to the bottom. The result is computed at run time. A constant count has to be in range, for rotations and shifts alike.

<!-- spec:begin compile -->

```ents
func align(n: u32) -> u32 => (n + 7) & ~7:u32  // round up to a multiple of 8
func low_byte(x: u64) -> u64 => x & 0xff:u64
func halve(x: i32) -> i32 => x >> 1            // keeps the sign
func spread(b: u8, n: u32) -> u32 => (b as u32) << n   // a u32 shift: b widened first
func lost(b: u8, n: u32) -> u32 => b << n      // a u8 shift, widened as it is returned
func sar(x: i8, n: u32) -> i32 => x >> n       // an i8 shift, with x's sign
func sar64(x: i8, n: u64) -> i64 => x >> n     // an i8 shift too: the count only counts
func bit(n: u8) -> u8 => 1:u8 << n             // a u8 shift
func with_bit(x: u64, i: u32) -> u64 => x | 1:u64 << i   // a u64 shift: the type of its value
func low_bits(x: i64, n: u32) -> i64 => x & ((1:i64 << n) - 1)   // an i64 shift, and an i64 - 1
func past(n: u32, m: u64) -> bool => ((1 << n) << m) == 0     // i32 shifts: a count is no width
func either(x: i64, n: u32, p: bool) -> i64 => x + if p { 1:i64 << n } else { 2:i64 << n }   // i64 shifts
func top_bit(z: u64, n: u32) -> u64 => max(z, 1:u64 << n)      // a u64 shift
func wide(n: u8) -> u32 {
  let w = 1:u32 << n                           // a u32 shift
  return w
}
func rotr(x: u32, n: u32) -> u32 => x >>> n
func swap_nibbles(b: u8) -> u8 => b <<< 4
func page(n: u8) -> u32 => 256:u32 << n        // a u32 shift
func big() -> u64 => 1:u64 << (32:u32)         // a u64 shift
data eight = [1:u8, 2, 3, 4, 5, 6, 7, 8]
func pick4(x: u32) -> u8 => eight[x & (1:u32 << (2:u32))]   // x & 4 is a u32#5

test "bits" {
  assert align(9) == 16
  assert low_byte(0x1234) == 0x34
  assert halve(-8) == -4
  assert spread(0x80, 4) == 0x800
  assert lost(0x80, 4) == 0
  assert sar(-128, 4) == -8
  assert sar64(-128, 4) == -8
  assert bit(7) == 128
  assert bit(8) == 0
  assert with_bit(0, 40) == 0x10000000000
  assert low_bits(-1, 40) == 0xffffffffff
  assert past(31, 1) && !past(30, 1)
  assert either(0, 40, false) == 0x20000000000
  assert top_bit(0, 40) == 0x10000000000
  assert wide(8) == 256
  assert rotr(1, 1) == 0x80000000
  assert swap_nibbles(0x12) == 0x21
  assert page(2) == 1024
  assert big() == 4294967296
  assert pick4(4) == 5 && pick4(3) == 1
}
```

```ents
func slot(n: u8) -> u32#4 => 1 << n                 // an i32 shift, whatever it is returned as
func byte(n: u8) -> u8 => 256 << n
func top() -> u8 => 1 << (8:u32)
func wide(n: u8) -> u32 => 1 << n
func with_bit(x: u64, i: u32) -> u64 => x | 1 << i
func twice(n: u32) -> i32 => (1 << n) << 40
```

```errors
cannot assign i32 to u32#4
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u32
mismatched operands for '|': i32 and u64 (write a cast, as in x as T)
shift count 40 is not below the width of i32, 32 bits
```

```ents
func mask(x: u32) -> u32 => x & -8
```

```errors
cannot assign int(-8) to u32
```

<!-- spec:end -->

### 4.3 Comparison Operators

| Operator | Description |
|----------|-------------|
| `<` | less than |
| `>` | greater than |
| `<=` | less or equal |
| `>=` | greater or equal |
| `==` | equal |
| `!=` | not equal |

A comparison gives a `bool`. What it compares:

- **Numbers** agree as for [arithmetic](#41-arithmetic-operators). An `i32` and a `u32` need a cast. Two literal operands take their common default.
- **Bools**, with `==` and `!=` only (`'<' cannot be applied to bool: cast it to an integer first`).
- **Pointers**, by identity, with a pointer of the same type alone: `==` and `!=` for every pointer, and all six, as unsigned addresses, for two many-pointers (`[*]T`). A mutable pointer compares with a read-only one of its type, as it converts to one, and a plain one with an optional one of its type (`?*[2]u8` with `*[2]u8`, not with `[*]u8`). A pointer is no slice: `p == s` for a `*[2]u8` and a `[]u8` is `'==' cannot be applied to *[2]u8 and []u8: a pointer is no slice: compare p[..] == s`. Anything else compares addresses as numbers, through `as u32`: `p == 8` is `'==' cannot be applied to *u8 and int(8): a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n`, `p < q` for two `*[4]u8`s is `'<' cannot be applied to *[4]u8 and *[4]u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)`, and a `*u8` and a `*u16` are `'==' cannot be applied to *u8 and *u16: pointers of two types compare as numbers, (p as u32) == (q as u32)`. Whether two equal literals share an address is unspecified, so `==` on their addresses is too. An addressed literal compared with a pointer to one value or to an array of a known length is laid out as a `let` of that type would be: `&["ab"]` beside a `*[2]u8` is one. Beside a slice or any other pointer its elements agree with the ones there, and it stays the kind of pointer it is in a `let` with no type: with `p: [*]i64`, `&[1, 2]` in `p < &[1, 2]` is a `*[2]i64`, which is no `[*]i64`.
- **Slices**, by identity, with `==` and `!=` only: two slices of one type are equal where they have the same address and the same length, whatever their elements hold (`'<' cannot be applied to []u8 and []u8: a slice compares with == and != only`). So two empty slices are equal only at the same address: with `s` the empty `(0, 0)` and an `n` of 0 that nothing proves, `(s[..n] ?? "x") == s` is false, as that range, tested, starts at 8, and `s[..0] == s` is true, as that one, proven, starts where `s` does ([4.8](#48-slicerange-syntax)). Comparing contents is a loop, or a library function.
- **Optionals** (`?*T`, `?[]T`), with `==` and `!=` only: with `none`, which asks whether it is none, and with another of the same type ([Optional Types](#optional-types)).

Nothing else compares: a struct, a tuple or an array is no operand (`'==' cannot be applied to Point and Point`). Compare them part by part: the fields, or the elements.

Comparisons group left to right but do not chain: `a < b < c` compares the bool `a < b` with `c`, which is an error, and `a == b == c` compares the bool `a == b` with `c`. With three bools that is allowed and means `(a == b) == c` (`false == false == true` is true); with numbers it is `mismatched operands for '==': bool and i32`. Write `a < b && b < c` and `a == b && b == c`.

`&&` and `||` take two bools and evaluate the right side only when it decides the result. `!` takes a bool (`operand of '!' must be bool, not u32`); it binds looser than a comparison, so `!x == y` is `!(x == y)`.

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

func same(p: Point, q: Point) -> bool => p.x == q.x && p.y == q.y
func below(a: i32, b: i32) -> bool => a < b
func below_u(a: u32, b: u32) -> bool => a < b
func below_mixed(a: i32, b: u32) -> bool => a as i64 < b
func inside(lo: u32, x: u32, hi: u32) -> bool => lo <= x && x < hi
func is_nan(x: f64) -> bool => x != x
func before(p: [*]u8, q: [*]u8) -> bool => p < q
func alike(s: []u8, t: []u8) -> bool => s == t           // the same address and length
func tested(s: []u8, n: u32) -> bool => (s[..n] ?? "x") == s   // of (0, 0) and n 0: at 8, tested
func proven(s: []u8) -> bool => s[..0] == s                    // where s is, proven

test "comparisons" {
  assert same(Point(1, 2), Point(1, 2))
  assert below(-1, 0)
  assert !below_u(0xFFFFFFFF, 0)
  assert below_mixed(-1, 0xFFFFFFFF) && !below_mixed(1, 0)
  assert inside(2, 3, 4)
  let zero = 0.0
  assert is_nan(zero / zero)
  assert before(8 as [*]u8, (0x80000000:u32) as [*]u8)       // unsigned addresses
  let s = "abcabc"
  assert alike(s[0..3], s[0..3]) && !alike(s[0..3], s[3..6]) && !alike(s[0..3], s[0..2])
  let e: []u8 = ((1 as [*]u8) - 1, 0)                        // the empty slice (0, 0)
  assert !tested(e, 0) && proven(e) && tested("", 0) && proven("")
}
```

```ents
type Point = (x: i32, y: i32)

func same(p: Point, q: Point) -> bool => p == q
func equal(s: []u8, t: []u8) -> bool => s < t
func less(a: bool, b: bool) -> bool => a < b
func zero(x: u32) -> bool => !x
func at(p: *u8) -> bool => p == 8
func order(p: *[4]u8, q: *[4]u8) -> bool => p < q
func mixed(p: *u8, q: *u16) -> bool => p == q
func same_cell(p: *mut u8, q: *u8) -> bool => p == q        // a mutable one compares with a read-only one
func at_8(p: *u8) -> bool => p as u32 == 8
func literal(p: *[2]i64) -> bool => p == &[1, 2]
func text(p: *[2]u8, q: *[2]u16) -> bool => p == &["ab"] && q == &"abcd"
func row(s: []i64) -> bool => s == [&[1], &[2, 3]][0]        // a row that is a slice
func many(p: [*]i64) -> bool => p < &[1, 2]
func part(s: []i64) -> bool => s == &[1, 2]
```

```errors
'==' cannot be applied to Point and Point
'<' cannot be applied to []u8 and []u8: a slice compares with == and != only
'<' cannot be applied to bool: cast it to an integer first
operand of '!' must be bool, not u32
'==' cannot be applied to *u8 and int(8): a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
'<' cannot be applied to *[4]u8 and *[4]u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
'==' cannot be applied to *u8 and *u16: pointers of two types compare as numbers, (p as u32) == (q as u32)
'<' cannot be applied to [*]i64 and *[2]i64: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
'==' cannot be applied to []i64 and *[2]i64: a pointer is no slice: compare p[..] == s
```

<!-- spec:end -->

### 4.4 Unary Operators

The prefix operators:

| Operator | Meaning | Operand | See |
|----------|---------|---------|-----|
| `-x` | negation | a number. Before a name or parentheses, `-` negates the [converted value](#explicit-casts). Directly before a number literal it is part of the literal. | [4.1](#41-arithmetic-operators) |
| `~x` | bitwise NOT | an integer | [4.2](#42-bitwise-operators) |
| `!x` | logical NOT, binding looser than comparisons | a bool | [4.3](#43-comparison-operators) |
| `&x` | the address of a literal, an element or a value in memory | | [Element Addresses and Writes](#element-addresses-and-writes) |
| `mut x` | a writable literal of its own | a literal | [The `mut` Keyword on Literals](#the-mut-keyword-on-literals) |

The postfix forms, which bind tightest and apply left to right:

| Form | Meaning | See |
|------|---------|-----|
| `x.name`, `x.0` | a field of a struct or tuple, also through a pointer to one | [2.7](#27-tuple-types), [2.8](#struct-field-access) |
| `p.*` | the value a `*T` points to | [2.5](#25-pointer-types) |
| `s.len`, `s.ptr` | the length and the pointer of a slice or array pointer | [2.5](#25-pointer-types), [2.6](#26-slices) |
| `p.u32` | the memory `p` reaches seen as `u32`s, with `p`'s extent: a `[]u32` of a slice, a `*[N]u32` of a pointer | [Type Views](#type-views) |
| `x[i]` | an element | [4.7](#47-bounds-checked-indexing) |
| `x[a..b]` | a range of elements, as a slice | [4.8](#48-slicerange-syntax) |
| `f(a, b)` | a call | [3.4](#34-functions) |
| `x.f(a, b)` | a method call, `f(x, a, b)` | [4.9](#49-method-call-syntax) |

<!-- spec:begin compile -->

```ents
func flag(b: bool) -> bool => -b
func invert(x: f64) -> f64 => ~x
```

```errors
'-' needs a number, not bool
'~' needs an integer, not f64
```

`mut` before anything but a literal is a syntax error:

```ents
func cell(x: u32) -> u32 {
  let p = mut x
  return 0
}
```

```errors
mut goes before a literal (an array, a string or a tuple), not before x
```

<!-- spec:end -->

### 4.5 Assignment and Compound Assignment

`target = value` stores a value. The target is a name followed by any number of suffixes, each a field `.x`, a tuple element `.0`, a dereference `.*`, an index `[i]`, a range `[a..b]` or a type view `.u32`:

| Target | What is written |
|--------|-----------------|
| `x` | a variable: a local, a parameter or a global |
| `p.x`, `t.0` | a field of a struct or tuple variable, or of the struct a pointer points to |
| `p.*` | the value a `*mut T` points to |
| `xs[i]` | an element, at an index known to be in range ([Element Addresses and Writes](#element-addresses-and-writes)) |
| `xs[a..b]` | every element of a range: a fill or a copy ([Filling and Copying](#filling-and-copying)) |
| `p.u32[i]` | an element of a type view ([Type Views](#type-views)) |

A name alone has to be a variable: a `def`, a `data` block and a function are not (`cannot assign to 'buf': it is not a variable`), and neither is a global imported from the host, which is read-only. With a suffix the name can be anything that leads to a place, so `buf[0] = 1` writes into a `data` block. Writing through a pointer needs a `*mut` one ([Mutability](#mutability)): `cannot write through const pointer — use *mut for mutable access`. Anything else is not a target, and is a syntax error: the result of a call (`get()[1] = 5`), and an expression in parentheses (`(p.*).x = 5`, `(p as *mut u32).* = 5`: a statement that starts with `(` is an assignment through a pattern, below). Name a call's result, or a cast, first: `let p = get()`, then `p[1] = 5`; the message shows that rewrite, and where the value is reached through a call it says it holds where the call gives a pointer, as a struct a call returns is a copy no assignment changes. A value with nothing after it is no place at all: `5 = x` and `get() = p` are `'get()' is a value, not a place: a place is a variable, or a field, element or .* reached from one`.

The value is checked against the target's type, as a `let` with that type checks it: a literal takes a type of its own kind, and a narrower number can widen within its kind.

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

data cells = mut [0:u32; 4]
global total: u64 = 0

func cell() -> *mut [4]u32 => cells

func fill(p: Point, n: u32) -> i32 {
  p.x = 5                       // a field of a variable
  let c = cell()
  c[1] = n                      // through the pointer a call gave
  cells[3] = 7                  // into a data block
  total = n                     // n widens to u64
  return p.x + p.y
}

test "assignment" {
  assert fill(Point(1, 2), 9) == 7
  assert cells[1] == 9 && cells[3] == 7
  assert total == 9
}
```

```ents
data cells = mut [0:u32; 4]

func cell() -> *mut [4]u32 => cells
func f() { cell()[1] = 5 }
```

```errors
a place being assigned starts with a name: where cell() gives a pointer, bind it first, 'let v = cell()', then 'v[1] = 5'
```

```ents
type F = (x: [4]i32)

func clear(w: u32, n: u32) {
  view(F, w as [*]mut u8)[..n] = 0
}
```

```errors
a place being assigned starts with a name: bind what it is reached through first, 'let v = view(F, w as [*]mut u8)', then 'v[..n] = 0'
```

```ents
type Point = (x: i32, y: i32)
def limit = 10
data buf = mut [0:u8; 4]

func f(p: *Point) {
  p.x = 1
  buf = buf
  limit = 3
}
```

```errors
cannot write through const pointer — use *mut for mutable access
cannot assign to 'buf': it is not a variable
cannot assign to 'limit': it is not a variable
```

<!-- spec:end -->

An assignment reads its whole value before it writes any of it, so a value can be rebuilt from itself, in a variable or in memory:

<!-- spec:begin compile -->

```ents
type Point = (x: i32, y: i32)

data spot = mut [Point(1, 2)]

func flip(p: Point, q: *mut Point) -> Point {
  p = Point(p.y, p.x)          // swaps the fields
  q.* = Point(q.y, q.x)        // and so does this, in memory
  return p
}

// A part that leaves is not assigned, nor are those after it; the
// parts before it may be
func partly(c: bool) -> i32 {
  let p = Point(1, 2)
  loop {
    p = Point(3, if c { break } else { 4 })
    break
  }
  return p.y
}

test "the value is read before it is written" {
  let p = flip(Point(3, 4), &spot[0])
  assert p.x == 4 && p.y == 3
  assert spot[0].x == 2 && spot[0].y == 1
  assert partly(false) == 4 && partly(true) == 2
}
```

<!-- spec:end -->

The same holds for a struct, tuple, slice or wide integer copied over a place that partly overlaps the one it is read from, and for a value that writes on its way: after `q.* = Point(1, if c { q.x = 9 ... })`, `q.x` is 1. Where a part of the value leaves the statement, a `break`, `continue` or `return` in it, this holds no longer: a value of several registers (a struct, a tuple, a slice) may be assigned part by part, left to right, or computed whole first, as the compiler finds cheaper, so the parts before the one that leaves may be assigned or not, and a program does not count on either. The part that leaves and those after it are not assigned. After `p = (3, if c { break } else { 4 })`, where `c` is true, `p.b` is what it was, and `p.a` is 3 or what it was. An enum is assigned whole or not at all, wherever it is held (a variable, a global, memory, a part of a struct or an array), since a value of it is always one of its variants ([2.9](#29-enum-types-algebraic-data-types)): after `e = Rect(3, if c { break } else { 4 })`, where `c` is true, `e` is what it was. The compiler does otherwise, a known bug: it leaves the tag of the new variant beside the old fields ([#925](https://github.com/creationix/encantis/issues/925)).

The target's address is evaluated once, and before the value, also for a compound assignment: `xs[next()] += 1` calls `next` one time, and `p.* = if c { p = q ... }` writes where `p` pointed before.

#### Assigning Several Variables

A pattern without `let` assigns to variables that exist, as `let` declares new ones ([3.3](#33-variables)): `(q, r) = divmod(17, 5)`. The parts of the pattern are positional, `(q, r) = v`, or by field name, `(x: a, y: b) = p`, with `(x:, y:) = p` short for `(x: x, y: y) = p`; a part can be a pattern itself, `(low, (high, wide)) = ...`, or `_` for a part it leaves. Each part is the name of a variable or a nested pattern of them: a field, an element or a pointer's target is no part (`(p.x, xs[0]) = v` is a syntax error, which shows the rewrite: bind the values with `let`, then assign each place), so assign those one by one. A compound assignment takes no pattern: `(a, b) += (1, 2)` is `a += 1` and `b += 2`, and `(b) += 1`, a name in parentheses, is `b += 1`. One variable is assigned without parentheses, `x = v`. A tuple, a struct and the several results of a call can be taken apart; a slice cannot (`cannot take apart a value of a type that is no tuple or struct: []u8`: read its `.ptr` and `.len`), and neither can a pointer (take apart `p.*`).

The statement starts with `(`, so it starts a line of its own, or follows `{`: a `(` at the start of a line never continues the line before ([1.6](#16-statements-and-line-breaks)). `set` was the keyword of this statement before, and is now refused, `set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v` ([1.4](#14-reserved-keywords)).

The whole value is computed before any variable is assigned where no part of it leaves the statement (above), so `(a, b) = (b, a)` swaps two variables. Where a part leaves, a `break` in it, the variables of the parts before it may be assigned or not, as for any assignment of several registers.

<!-- spec:begin compile -->

```ents
type Point = (x: f64, y: f64)

func divmod(a: u32, b: u32) -> (u32, u32) => (a / b, a % b)

// The sum of the decimal digits of n.
func digit_sum(n: u32) -> (total: u32) {
  total = 0
  let d: u32 = 0
  while n != 0 {
    (n, d) = divmod(n, 10)         // n and d exist: the pattern assigns them
    total += d
  }
}

// The n-th Fibonacci number.
func fib(n: u32) -> (a: u64) {
  a = 0
  let b: u64 = 1
  for _ in n {
    (a, b) = (b, a + b)            // both are computed before either is assigned
  }
}

// The highest point of ps, or (0, 0) when none is above it.
func highest(ps: []Point) -> (x: f64, y: f64) {
  x = 0.0
  y = 0.0
  for p in ps {
    if p.y > y {
      (x:, y:) = p                 // x = p.x, y = p.y
    }
  }
}

test "a pattern assigns variables that exist" {
  assert digit_sum(4096) == 19
  assert fib(10) == 55
  let top = highest(&[Point(1.0, 2.0), Point(3.0, 5.0), Point(4.0, 1.0)])
  assert top.x == 3.0 && top.y == 5.0
}
```

<!-- spec:end -->

A pattern assigns what `=` would: a tuple literal, or an `if` whose branches give one, is checked against the types of the variables it assigns, as a `let` with those types would check it. Each constant takes its variable's type and each value widens to it:

<!-- spec:begin compile -->

```ents
func parts(n: i32) -> f64 {
  let wide: i64 = 0
  let ratio: f32 = 0.0
  let mean: f64 = 0.0
  let (low, high) = (0, 0)
  (wide, ratio, mean) = (5000000000, 1.0, n to f64)   // an i64, an f32 and an f64
  (low, (high, wide)) = (1, (2, 3))
  return mean + ((low + high) to f64)
}

test "a pattern checks a literal against its variables" {
  assert parts(4) == 7.0
}
```

<!-- spec:end -->

Any other value is already computed, in its own types, also where it is the value of a branch or a part of a tuple literal (`(a, b) = if p { v } else { (3, 4) }` is as `(a, b) = v`), and each variable is assigned its field: `(a, b) = v` is `a = v.0` and `b = v.1`, with the conversions those have and no others. So a number widens ([2.10](#210-type-conversions)), and a pointer to an array is a slice of its length, but nothing narrows, no integer becomes a float, and a field that is a struct or tuple itself sets only a variable of its type. Each field is converted on the stack, just before its variable is set: `(total, _) = pair()` with `total: i64` and an `i32` field is `call $pair`, `drop`, `i64.extend_i32_s`, `local.set $total`. A named part names a field the value has, and every variable has to exist:

<!-- spec:begin compile -->

```ents
type Point = (x: f64, y: f64)

func pair() -> (i32, f32) => (1, 2.0)

func f(p: Point) {
  let small: u8 = 0
  let ratio: f64 = 0.0
  (small, ratio) = pair()      // the f32 widens, the i32 fits no u8
  (ratio, _) = pair()
  (small, small) = (1, 2)
  (z: ratio) = p
  (sum, ratio) = (1, 2.0)
}
```

```errors
cannot assign to 'small' (u8) from a field of type i32
cannot assign to 'ratio' (f64) from a field of type i32
'small' is assigned by two parts of the pattern
field 'z' not found in Point
cannot assign to 'sum': not defined
```

```ents
func pick(p: bool, v: (u8, u8)) -> u32 {
  let a: u16 = 0
  let b: u16 = 0
  let c: i64 = 0
  (a, b) = if p { v } else { (3, 4) }        // u8s, each set to a u16
  (c, (a, b)) = (a, (b, a))
  (c, (a, b)) = if p { (5, v) } else { (6, v) }
  return a:u32 * 10 + b
}

test "a value in a branch is taken apart as it is by itself" {
  assert pick(true, (1, 2)) == 12 && pick(false, (1, 2)) == 12
}

data bytes: *[3]u8 = [1, 2, 3]
global total: i64 = 0

func counted(n: i32) -> (*[3]u8, (i32, f32)) => (bytes, (n, 0.5))

func take(n: i32) -> f64 {
  let s: []u8 = ""
  let half: f64 = 0.0
  (s, (total, half)) = counted(n)            // s = v.0, total = v.1.0, half = v.1.1
  return half + (s.len to f64)
}

test "each variable is assigned its field, which widens" {
  assert take(-7) == 3.5
  assert total == -7
}
```

```ents
type Land = (owner: u32, food: u32)

export func swap(a: *mut Land, b: *mut Land) {
  (a.owner, b.owner) = (b.owner, a.owner)
}
```

```errors
a pattern assigns variables only, not fields or elements: write 'let (a_owner, b_owner) = (b.owner, a.owner)', then 'a.owner = a_owner' and 'b.owner = b_owner'
```

<!-- spec:end -->

A pattern by position has exactly one part for each field of the value, `_` for a field it leaves ([6.4](#64-let-destructuring)): `(a, _, c) = f()`. More parts or fewer are an error, as for a `let` (`tuple has 2 fields, but pattern has 3`, `tuple has 3 fields, but pattern has 2: a pattern by position has a part for each field, _ for one it skips`). A variable is assigned by one part only, nested parts and globals included, as one of two values would be lost: `(a, a) = (x, y)` is `'a' is assigned by two parts of the pattern`.

#### Compound Assignment

Compound assignment combines an operation with assignment, on any target:

| Operator | Equivalent |
|----------|------------|
| `x += n` | `x = x + n` |
| `x -= n` | `x = x - n` |
| `x *= n` | `x = x * n` |
| `x /= n` | `x = x / n` |
| `x %= n` | `x = x % n` |
| `x &= n` | `x = x & n` |
| `x \|= n` | `x = x \| n` |
| `x ^= n` | `x = x ^ n` |
| `x <<= n` | `x = x << n` |
| `x >>= n` | `x = x >> n` |
| `x <<<= n` | `x = x <<< n` |
| `x >>>= n` | `x = x >>> n` |

The target is evaluated once, so `xs[next()] += 1` calls `next` one time. The result goes back into `x`, so `n` widens to the type of `x`, never the other way: with `total: u32` and `small: u8`, `total += small` is fine and `small += total` is an error (`cannot assign u32 to u8`): write `small += total as u8`. A shift count (`x <<= n`) can be any integer type, and the shift keeps `x`'s type: with `s: u8` and `n: u32`, `s <<= n` shifts and keeps the low 8 bits, as `s = s << n` does, since `s << n` is a `u8` ([4.2](#42-bitwise-operators)). A many-pointer takes `+=` and `-=` of a count of elements ([4.6](#46-pointer-operations)).

The result has to fit a range `x`'s type carries ([Ranged Integers](#ranged-integers)), as in the plain `x = x op n`, whose `x` on the right is read with the range it has there (after `assert i < 5`, an `i: u32#16` takes `i += 11`): with `let i: u32#16 = k & 15`, `i &= 7`, `i >>= 1`, `i /= 2` and `i %= 9` keep it, while `i += 1` and `i *= 3` give a range past it (`cannot assign u32#17 to u32#16 (the result of '+=')`, `cannot assign u32#46 to u32#16 (the result of '*=')`), and `i -= 1` where `i` may be 0, `i <<= 1`, `i |= 1` and `i ^= 1` give a plain `u32` (`cannot assign u32 to u32#16 (the result of '-=')`): all are errors, since `buf[i]` on a `*[16]u8` is proven by the range. With a plain variable `n`, `i += n` is refused at `n` (`cannot assign u32 to u32#16`), and with a ranged one it is checked by the range of the sum, as `i *= n` is by the product's: with `n: u32#2`, `i *= n` keeps `i` a `u32#16`, and `i += n` can be 16. Either way `i` keeps the range it is declared with: after `i &= 7` it is still a `u32#16`. To step a ranged index, bring it back into range (`i = (i + 1) & 15`) or keep it in a plain `u32`. A `let` with no type, `let i = k & 15`, is such a plain `u32`: its range lasts up to its first assignment, a compound one too, and any result can be assigned to it ([Ranged Integers](#ranged-integers)).

<!-- spec:begin compile -->

```ents
data counts = mut [0:u32; 16]
global calls: u32 = 0

func slot(k: u32) -> u32#16 {
  calls += 1
  return k & 15
}

func tally(k: u32, n: u8) {
  counts[slot(k)] += n          // slot is called once; n widens to u32
}

func mix(h: u32, b: u8) -> u32 {
  h ^= b
  h *= 16777619
  h <<<= 5
  return h
}

func toward_zero(i: u32#16) -> u32 {
  i /= 2                        // at most 7
  if i > 0 { i -= 1 }           // i is not 0, so it does not wrap
  return counts[i]
}

test "compound assignment" {
  tally(17, 3)
  tally(1, 4)
  assert counts[1] == 7
  assert calls == 2
  assert toward_zero(5) == 7    // counts[1]
  assert mix(0, 1) == 0x20003260
}
```

```ents
func f(small: u8, total: u32, k: u32) {
  small += total
  let i: u32#16 = k & 15
  i += 1
  i <<= 1
}
```

```errors
cannot assign u32 to u8
cannot assign u32#17 to u32#16 (the result of '+=')
cannot assign u32 to u32#16 (the result of '<<=')
```

<!-- spec:end -->

### 4.6 Pointer Operations

#### Arithmetic

`p + n` and `p - n`, with `p` a many-pointer `[*]T` and `n` an integer of at most 32 bits, move `p` by `n` **elements**, as `p[n]` indexes, and give a `[*]T` again; `p += n` and `p -= n` move a pointer variable. `p + n` is the address `n * sizeof(T)` bytes on. A byte offset goes through a `[*]u8`: `((p as [*]u8) + 3) as [*]u32`. There is no pointer difference: the distance between two pointers is the difference of their addresses, `(q as u32) - (p as u32)`, in bytes. Nothing checks that the result is not address 0: `p - 1` with `p` at address 1 is a `[*]T` of 0, which passes for a `?[*]T` as none ([An address from a number](#25-pointer-types)). Two many-pointers of one type are ordered by their addresses, as unsigned numbers ([4.3](#43-comparison-operators)), which is how a loop walks one to an end:

<!-- spec:begin compile -->

```ents
data words = [10:u32, 20, 30, 40]

func sum(p: [*]u32, n: u32) -> (total: u32) {
  total = 0
  let end = p + n
  while p < end {
    total += p[0]
    p += 1                      // the next u32, 4 bytes on
  }
}

func gap(p: [*]u32, q: [*]u32) -> u32 => (q as u32) - (p as u32)

test "pointer arithmetic counts elements" {
  assert sum(words, 4) == 100
  assert sum((words as [*]u32) + 2, 2) == 70
  assert gap(words, (words as [*]u32) + 3) == 12
  assert (((words as [*]u8) + 4) as [*]u32)[0] == 20
}
```

```ents
func skip(s: []u8) -> []u8 => s + 1
func next(p: ?*u8) -> ?*u8 => p + 1
```

```errors
'+' cannot be applied to []u8 and int(1)
cannot use '+' on ?*u8: it may be none — resolve it with 'if let' or '??' first
```

Nothing else computes with a pointer:

```ents
func one(p: *u32) -> *u32 => p + 4
func four(p: *[4]u32) -> *[4]u32 => p + 4
func gap(p: [*]u32, q: [*]u32) -> u32 => q - p
func both(p: [*]u8, q: [*]u8) -> [*]u8 => p + q
func twice(p: [*]u8) -> [*]u8 => p * 2
func low(p: [*]u8) -> u32 => p & 7
func first(p: [*]u8) -> [*]u8 => 4 + p
func step(p: *u32) {
  p += 4
}
```

```errors
'+' cannot be applied to *u32 and int(4): only a many-pointer moves (cast it, as [*]u32)
'+' cannot be applied to *[4]u32 and int(4): only a many-pointer moves (cast it, as [*]u32)
'-' cannot be applied to [*]u32 and [*]u32: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)
'+' cannot be applied to [*]u8 and [*]u8: a pointer moves by a number of elements
'*' cannot be applied to [*]u8 and int(2): a pointer moves by + and - alone
'&' cannot be applied to [*]u8 and int(7): a pointer moves by + and - alone
'+' cannot be applied to int(4) and [*]u8: write the pointer first, p + n
'+=' cannot be applied to *u32 and int(4): only a many-pointer moves (cast it, as [*]u32)
```

<!-- spec:end -->

A slice takes no arithmetic: take a range of it instead (`s[1..]`, [4.8](#48-slicerange-syntax)). An optional pointer is resolved first. Write the pointer first: `n + p` is not a pointer. A `*T` or a `*[N]T` is cast to a many-pointer to move it (`(p as [*]u32) + 1`): a `*[4]u32` moved on would still claim its four elements.

#### Indexing

`p[i]` on a many-pointer `[*]T` is the element `i` places on: the byte offset is `i * sizeof(T)`, and `p[n]` is `(p + n)[0]`. A many-pointer has no length, so its index is never checked ([4.7](#47-bounds-checked-indexing)), and `p[-1]` is the element before the one `p` points to.

A `*T` points to one `T`: `p[0]` is that `T`, as `p.*` is, and any other index is an error (`cannot index *u8 past its one element: read it with .*, or index a [*]u8`). A pointer to elements read one after another is a `[*]T`; on a `[*]T`, read the first element as `p[0]`.

`.*` loads what a pointer of known size points at: the `T` of a `*T`, and all N elements of a `*[N]T` as a `[N]T` value. A slice, a many-pointer `[*]T` and a terminated `*[!]T` have no whole value to load or store: `.*` of one, read or written, is `cannot use .* on [*]u32 - use [0] to access the first element`. Index them (`p[0]`).

An array pointer, a slice and their elements are indexed with a bounds check where the index is not known to be in range: [4.7](#47-bounds-checked-indexing).

<!-- spec:begin compile -->

```ents
data nums = [10:i32, 20, 30, 40]

func third(p: [*]i32) -> i32 => p[2]          // 8 bytes on, as p + 2 is
func before(p: [*]i32) -> i32 => p[-1]
func first(p: *i32) -> i32 => p[0]            // the same as p.*

test "a many-pointer indexes by elements" {
  assert third(nums) == 30
  assert third((nums as [*]i32) + 1) == 40
  assert before((nums as [*]i32) + 2) == 20
  assert first(&nums[1]) == 20
}
```

```ents
func second(p: *i32) -> i32 => p[1]
```

```errors
cannot index *i32 past its one element: read it with .*, or index a [*]i32
```

```ents
data name: *[!]u8 = "abc"
func first(p: [*]u32) -> u32 => p.*
func whole() -> u8 => name.*
```

```errors
cannot use .* on [*]u32 - use [0] to access the first element
cannot use .* on *[!]u8 - use [0] to access the first element
```

<!-- spec:end -->

#### Type Views

A type view reads and writes the memory a pointer or slice reaches as elements of another type, and keeps its source's extent, counted in the view's elements and rounded down. `p.T`, where `T` is the name of a number type (an integer type, `f32` or `f64`), is:

| `p` | `p.T` |
|---|---|
| `[]U`, `[]mut U`, of length `n` | `[]T`, `[]mut T`, of length `n × sizeof(U) / sizeof(T)` |
| `*U`, `*[N]U`, a pointer to anything of `S` bytes | `*[S / sizeof(T)]T`, `*mut` for a `*mut`: `*[8]u8` gives a `*[2]u32`, a `*u64` a `*[2]u32`, a `*[7]u8` a `*[3]u16` |
| `[*]U`, `[*]mut U` | `[*]T`, `[*]mut T`: no extent, unchecked as any many-pointer |

So `p.u32[i]` is the `i`-th 32-bit word from `p` (bytes `4 * i` to `4 * i + 3`, little-endian), and its index is proven or checked like any index of a `*[N]T` or a slice ([4.7](#47-bounds-checked-indexing)): a constant or ranged index is a plain load, `p.u32[i] ?? 0` checks a run-time one, and `p.u32[2]` on a `*[8]u8` is `index 2 out of bounds for *[2]u32`. A view is as mutable as its source: `.u32` on a `[]mut u8` is a `[]mut u32`, and `p.u32[i] = v` writes one. A view of memory that holds what not every bit pattern is (a `bool`, an enum, a pointer, ...) only reads: bytes written into a `bool` would make it no `bool`, so `.u8` of a `*mut bool` is a `*[1]u8`. Counts round down: `.u32` on a `[]u8` of length 7 has one element, and the last 3 bytes are not part of it. A view needn't start at a multiple of its element's size: an unaligned load is valid in wasm, and native code reads it with loads that allow it. The view of a slice is its address and its length worked out once, as in the table; the view of a pointer is the same address, and computes nothing.

<!-- spec:begin compile -->

```ents
data block = mut [1:u8, 2, 3, 4, 5, 6, 7, 8]

func word(i: u32#2) -> u32 => block.u32[i]   // bytes 4i to 4i + 3; block.u32 is a *mut [2]u32
func set_word(i: u32, v: u32) {
  if let w = &block.u32[i] { w.* = v }
}
func half(p: [*]u8, i: u32) -> u16 => p.u16[i] // unchecked, as a [*]u16
func low(x: *u64) -> u32 => x.u32[0]
func words(s: []u8) -> u32 => s.u32.len
func at(s: []u8, i: u32) -> u32 => s.u32[i] ?? 0

test "a view reads memory as another type, in its own elements" {
  assert word(1) == 0x08070605                 // little-endian
  set_word(0, 0x0A0B0C0D)
  assert block[0] == 0x0D
  assert half(block, 1) == 0x0A0B
  assert low(&0x1122334455667788) == 0x55667788
  assert block.u32.len == 2 && block.u16.len == 4
  assert words("abcdefg") == 1                 // 7 bytes: one u32, rounded down
  assert at("abcdefg", 1) == 0
}
```

<!-- spec:end -->

A view of a fixed extent is a pointer to an array, so it is ranged and looped over as one ([4.8](#48-slicerange-syntax), [5.2](#52-loops)): `p.u8[..]` is the bytes at `p` as a `[]u8`, or a `[]mut u8` when `p` is mutable.

<!-- spec:begin compile -->

```ents
// The sum of the four bytes of x.
func byte_sum(x: *u32) -> (total: u32) {
  total = 0
  for b in x.u8 {
    total += b
  }
}

data cell = mut 0:u32

test "a view is looped over as its elements" {
  cell.* = 0x04030201
  assert byte_sum(cell) == 10
  cell.u16[1] = 0
  assert byte_sum(cell) == 3
}
```

<!-- spec:end -->

**Only types with a known byte representation are viewed:** types whose every bit pattern is a value, laid out the same everywhere. These are the integer types, `f32` and `f64`, and structs, tuples and arrays made only of them. A `bool` is no view (`.bool is no view: a bool has bit patterns that are no bool; read the bytes, .u8, and compare them (b != 0)`), and neither are ranged integers, enums, pointers, slices and optionals, which have bit patterns that are no value of theirs. Since every bit pattern is a value, a view's loads are never validated. `p.T` is the spelling for a number type; for a struct, a tuple or an array the builtin `view(T, p)` is the same rule ([10.5](#105-memory-views)): `view(Pt, bytes)` on a `[]u8` of 20 bytes is a `[]Pt` of two 8-byte points.

In a generic, the class of a type parameter says what may be viewed ([8.3](#83-requirements)). Every `int` and `float` is such a number, so memory of a `T` of either is viewed as any is and written through the view, and `view(T, p)` views memory as `T`s. Every `ord` and `eq` lies in memory, but may be a ranged integer, a pointer or a `bool`, so a view of one only reads, and nothing is viewed as one. A `T` of no class may be a function, which has no size in memory: `cannot view *[4]T: T may be a function, which has no size in memory: give it a class, as in comptime T: eq`. How many elements a view has depends on the size of `T`, so an index or a length of it is each instance's to check, as with `sizeof(T)` ([8.7](#87-comptime-value-parameters)).

A terminated array has no extent a view can keep: `z.u32` of a `*[!]u8` is `cannot view *[!]u8: a terminated array has no length to view; make it a slice first, cstr(z)`. An optional is resolved first. A value held in registers has no memory to view: a view on a number or on an array held by value is an error, `.u8 views memory through a pointer: 'x' is a u32 held in a register (write x as u8 to convert it)`.

<!-- spec:begin compile -->

```ents
func half(s: []u8) -> u16 => s.u16[1] ?? 0      // bytes 2 and 3
func put(s: []mut u8) {
  if let w = &s.u16[0] { w.* = 0x4241 }
}

data b = mut [0:u8; 4]

test "a view on a slice is a slice" {
  assert half("abcd") == 0x6463
  assert half("abc") == 0                      // one u16 only
  put(b)
  assert b[0] == 0x41 && b[1] == 0x42
}
```

```ents
func byte(x: u32) -> u8 => x.u8
func word(x: u8) -> u32 {
  let a = [x, 2, 3, 4]
  return a.u32[0]
}
func flag(p: *[4]u8) -> bool => p.bool[0]
func text(z: *[!]u8) -> u32 => z.u32.len
func word2(p: *[8]u8, i: u32) -> u32 => p.u32[i]
```

```errors
.u8 views memory through a pointer: 'x' is a u32 held in a register (write x as u8 to convert it)
.u32 views memory through a pointer: 'a' is a [4]u8 held by value
.bool is no view: a bool has bit patterns that are no bool; read the bytes, .u8, and compare them (b != 0)
cannot view *[!]u8: a terminated array has no length to view; make it a slice first, cstr(z)
runtime index on *[2]u32 requires 'if let' or '??'
```

<!-- spec:end -->

A view is the memory seen as elements, not one of them, so assigning to it is an error (`cannot assign to .u32: it is the memory seen as *mut [2]u32, not the u32 at its start — write .u32[0] = value to store one`): read `p.u32[0]` and write `p.u32[0] = v`.

A member is a type view only when its whole name is a primitive type's. The name after the dot is a whole identifier ([1.2](#12-identifiers)), so a name that merely starts like one, `s.boolish`, `p.i8_le`, `v.u32s()`, `x.u32_count`, is a field or a method ([4.9](#49-method-call-syntax)). A `-` after the view subtracts from it: `p.u32-1` is `p.u32 - 1`, which is how the formatter prints it (on a `[*]u8`; moving a `*[N]T` is refused, as it is for any array pointer).

### 4.7 Bounds-Checked Indexing

An index is an integer of at most 32 bits, signed or not (`an index must be an integer of at most 32 bits, not i64`). It is an offset into 32-bit memory, read as an unsigned number, so a negative one is past any length: `xs[i] ?? 0` with `i: i32` equal to `-1` is `0`, and a negative constant index into a `*[N]T` is an error (`index -1 out of bounds for *[4]u32`). A many-pointer checks nothing, and there `p[-1]` is the element before the one `p` points to.

Whether an index into an array pointer or a slice is checked depends on what is known about it when the program is compiled.

**A proven index** needs no check. A constant index into a `*[N]T` is checked against `N` when the program is compiled, and so is a ranged index (`u32#4`, [Ranged Integers](#ranged-integers)), whose type says it is below its bound:

<!-- spec:begin compile -->

```ents
data table = [10, 20, 30, 40]               // *[4]i32

func ends() -> i32 => table[0] + table[3]   // 0 and 3 are below 4
func pick(i: u32#4) -> i32 => table[i]      // so is any u32#4

test "a proven index is read directly" {
  assert ends() == 50
  assert pick(2) == 30
}
```

```ents
data table = [10, 20, 30, 40]

func past() -> i32 => table[4]
func wide(i: u32#5) -> i32 => table[i]
```

```errors
index 4 out of bounds for *[4]i32
index type u32#5 may exceed *[4]i32 bounds
```

<!-- spec:end -->

A proven index can still be given to `??` or `if let`, which take any index into a slice or a `*[N]T`, its element's address and a range, proven or not: knowing more of an index never makes a program wrong. Where it is proven there is nothing to test, so `table[2] ?? 0` is `table[2]`, its fallback never used, and the branch of `if let p = &table[2]` always runs, its `else` never. That holds for every proof: a constant, a range (`x % 10`, a ranged type), a comparison before it (`assert x < table.len`) and a range with bounds that fit (`buf[1..3]`, [4.8](#48-slicerange-syntax)), so a generic over `*[n]T` can write `p[2..] ?? ""` for every `n` (for an `n` below 2 the range is out of bounds, as `p[1] ?? 0` is for an `n` of 1). The address and the range are then a plain `*T` and `[]T`, which `if let`, `??` and `== none` take wherever they come from ([Optional Types](#optional-types)).

<!-- spec:begin compile -->

```ents
data buf = [1:u8, 2, 3, 4]

func middle() -> []u8 => buf[1..3] ?? ""            // the fallback is never used
func length() -> u32 {
  if let s = buf[1..3] { return s.len }              // always taken
  return 0
}
func tail2(comptime n: u32, p: *[n]u8) -> []u8 => p[2..] ?? ""

func at(x: u32) -> u8 {
  assert x < buf.len
  if let p = &buf[x] { return p.* }                  // always taken, with no test
  return 0
}
func masked(x: u32) -> u8 => buf[x & 3] ?? 0         // buf[x & 3]
func held(x: u32) -> u8 {
  let t = (&buf[x % 4], x)
  if let p = t.0 { return p.* }                      // a *u8: taken, as a ?*u8 would be
  return 0
}

test "a proven range is taken by ?? and if let" {
  assert at(1) == 2 && masked(6) == 3 && held(7) == 4
  assert middle().len == 2
  assert length() == 2
  assert tail2(buf).len == 2
}
```

<!-- spec:end -->


A slice's length is only known at run time, so no type proves an index into one, and a constant index is checked like any run-time one, `s[0] ?? 0` or `if let`, where nothing is known of the length. A comparison of the two proves it, wherever it holds ([Where a comparison holds](#ranged-integers)): `s[i]` after `assert i < s.len`, `s[0]` in `while s.len > 0 { … }`, `s[k]` in `for k in s.len` and in `for k, x in s`, and `s[i]` in `return s[i] when i < s.len`. So does a comparison that says the index is a number below what is at most the length, and cannot have wrapped ([A sum that cannot wrap](#ranged-integers)): `s[s.len - 1]`, the last element, where `s.len` is not 0, and `s[n - 1]` after `assert n > 0 && n <= s.len`. It is then a plain load or store, as into a `*[N]T`. The length of data is a number, so `names[1]` is proven for a `data names: [][]u8` of three, and `s[a..b][0]` is for constants `a` and `b` that fit.

<!-- spec:begin compile -->

```ents
data names: [][]u8 = ["Alice", "Bob", "Charlie"]
data nums = mut [4:u32, 8, 15, 16]

func swap(s: []mut u32, a: u32, b: u32) {
  assert a < s.len && b < s.len
  let t = s[a]
  s[a] = s[b]
  s[b] = t
}
func last(s: []u32) -> u32 {
  return 0 when s.len == 0
  return s[s.len - 1]            // s.len is 1 or more, so one less is below it
}
func total(s: []u32) -> (sum: u32) {
  sum = 0
  while s.len > 0 {
    sum += s[0]
    s = s[1..]
  }
}

test "a comparison with the length proves an index into a slice" {
  swap(nums, 0, 3)
  assert nums[0] == 16 && nums[3] == 4
  assert last(nums) == 4 && last(nums[..0]) == 0
  assert total(nums) == 43
  assert names[1].len == 3
}
```

<!-- spec:end -->

A ranged index whose range may pass `N` proves nothing, and is checked like any run-time index: `if let` or `??` resolves it, and anywhere else it is an error.

**A run-time index** is checked when the program runs, by `??` or `if let`, and only there: anywhere else an index that isn't proven is an error, `runtime index on [][]u8 requires 'if let' or '??'`. `??` gives a fallback for an index out of range, and `if let` branches on it:

<!-- spec:begin compile -->

```ents
data names: [][]u8 = ["Alice", "Bob", "Charlie"]

func name(i: u32) -> []u8 => names[i] ?? "Unknown"

func initial(i: u32) -> u8 {
  if let n = names[i] {         // n is a []u8 here: i was in range
    return n[0] ?? '?'
  }
  return '-'
}

test "a run-time index is resolved with ?? or if let" {
  assert name(1).len == 3
  assert name(7).len == 7
  assert initial(2) == 'C'
  assert initial(3) == '-'
}
```

<!-- spec:end -->

**Elements of numbers** are resolved the same way, where they are written, by `??` or `if let` (no value of a `u8` or an `i32` is left over to mean none, so the element can't be taken first and tested after):

<!-- spec:begin compile -->

```ents
data values = [1, 2, 3, 4]

func get(i: u32) -> i32 => values[i] ?? 0
func twice(i: u32) -> i32 {
  if let v = values[i] {
    return v * 2
  }
  return -1
}

test "an element of numbers is resolved on the spot" {
  assert get(3) == 4
  assert get(4) == 0
  assert twice(1) == 4
  assert twice(-1 as u32) == -1
}
```

```ents
data values = [1, 2, 3, 4]

func get(i: u32) -> i32 => values[i]
```

```errors
runtime index on *[4]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

<!-- spec:end -->

**A proof never changes a type.** `xs[i]` is always a value of the element type, proven or not; whether the index is proven decides only whether it is accepted where it stands (type-system.md §5.14). An element at an index that isn't proven is never kept to be resolved later: `let held = names[i]` and `names[i].len` are errors, and `(names[i] ?? "").len` is not. The slice that `??` gives has a run-time length of its own, so an index into it is resolved again. To keep an element that may be missing, make the optional where the index is checked, `if let n = names[i] { n } else { none }`:

<!-- spec:begin compile -->

```ents
data names: [][]u8 = ["ab", "cde"]

func first(i: u32) -> u8 => (names[i] ?? "")[0] ?? 0

func size(i: u32) -> u32 {
  let held: ?[]u8 = if let n = names[i] { n } else { none }
  let n = held ?? "none"
  return n.len
}

test "a slice that ?? gives is indexed like any slice" {
  assert first(1) == 99
  assert first(5) == 0
  assert size(0) == 2
  assert size(9) == 4
}
```

```ents
data names: [][]u8 = ["ab", "cde"]

func first(i: u32) -> u8 => (names[i] ?? "")[0]
func size(i: u32) -> u32 => names[i].len
func held(i: u32) -> u32 {
  let h = names[i]
  return 0
}
```

```errors
index 0 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on [][]u8 requires 'if let' or '??'
runtime index on [][]u8 requires 'if let' or '??'
```

<!-- spec:end -->

When the elements are optionals themselves (`[]?*T`), `if let` and `??` check the index and then the element, whether the index is proven or not: `if let p = paths[i]` binds a `*T` when `i` is in range and the element there is not none. An array value of optionals (`[3]?*T`, held in registers or as a field of a struct in memory, `t.a[1]`) is indexed only by a constant in range, so there they check the element.

#### The `??` Operator

`a ?? b` is the value of `a`, an optional, an index or a range, or a plain pointer or slice, when it has one, and `b` otherwise: a fallback for an optional pointer or slice that is none, or for an index or range out of bounds. `b` is evaluated only when it is needed. The result is the plain, non-optional type, and `b` has to be a value of it, its range aside: the result has the larger of the two bounds ([Ranged Integers](#ranged-integers)), so `bytes[i] ?? 255`, for a `bytes: []u32#16`, is a `u32#256`. A number is no pointer there, as anywhere a pointer is wanted ([2.5](#25-pointer-types)): with `p: ?*u32`, `p ?? 64` is an error, and the address 64 is written `p ?? 64 as *u32`.

`??` binds more loosely than every other operator, and its left side is a postfix expression: a name, a call, an index, a range, a member, or anything in parentheses. So `xs[i] ?? 0 + 1` is `xs[i] ?? (0 + 1)`, and an operator on the left needs parentheses: `(xs[i] ?? 0) == 0`. So does a prefix operator or a cast on the left: `&cells[i] ?? &spare[0]` is a syntax error, and `(&cells[i]) ?? &spare[0]` is the address of the element, or of `spare[0]` where `i` is out of range. It does not chain: `a ?? b ?? c` is a syntax error. To try one value after another, group to the right: in `a ?? (b ?? c)`, `b ?? c` is the fallback of `a`. Grouped to the left, `(a ?? b) ?? c` has nothing left to resolve, as `a ?? b` is not an optional: it is `a ?? b` where that is a pointer or a slice, and an error where it is an element of another type.

<!-- spec:begin compile -->

```ents
data names: [][]u8 = ["ab", "cde"]
data primes = [2:u32, 3, 5, 7]

func name(i: u32) -> []u8 => names[i] ?? "?"
func read(p: ?*u32) -> u32 => (p ?? &0).*
func at(p: ?*u32) -> *u32 => p ?? 64 as *u32        // the address 64 when p is none
func missing(i: u32) -> bool => (primes[i] ?? 0) == 0
func either(i: u32, j: u32) -> u32 => primes[i] ?? (primes[j] ?? 1)
func rest(buf: []mut u8, i: u32) -> []mut u8 => buf[i..] ?? []

data room = mut [1:u8, 2, 3]

test "?? gives a fallback" {
  assert name(1).len == 3
  assert name(9).len == 1
  assert read(&primes[3]) == 7
  assert read(none) == 0
  assert at(none) as u32 == 64
  assert missing(4) && !missing(0)
  assert either(9, 2) == 5
  assert either(9, 9) == 1
  assert rest(room, 1).len == 2 && rest(room, 4).len == 0
}
```

```ents
data primes = [2:u32, 3, 5, 7]

func pick(i: u32, j: u32) -> u32 => (primes[i] ?? primes[j]) ?? 1
func missing(i: u32) -> bool => primes[i] ?? 0 == 0   // primes[i] ?? (0 == 0)
func at(p: ?*u32) -> *u32 => p ?? 64
func rest(buf: []mut u8, i: u32) -> []mut u8 => buf[i..] ?? ""
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
?? requires an optional expression or bounds-checked index
cannot assign bool to u32
cannot assign u32 to bool
cannot assign int(64) to *u32: an address needs an explicit cast (64 as *u32)
a literal is constant: write `[]` for an empty []mut u8
```

<!-- spec:end -->

When the left side is mutable (a `?*mut T`, a `?[]mut T`, or an index or range of a mutable array) and the whole `??` is given where the const type (`*T`, `[]T`) is wanted, the fallback is checked as that const type, so a plain literal works: `count(buf[i..] ?? "")`, with `buf` a `*mut [8]u8` and `count` taking a `[]u8`, is a `[]u8`. Where the mutable type is wanted, or nothing gives a type, the fallback must be mutable too: `let s = buf[i..] ?? ""` is ``a literal is constant: write `[]` for an empty []mut u8``, and `let s = buf[i..] ?? []` is a `[]mut u8`. A fallback with bytes to write is the name of a `data` written `mut`; `mut ""` is refused here, as everywhere outside a `data` ([1.5](#the-mut-keyword-on-literals)).

#### `if let` Bindings

`if let name = value { ... }` runs its first branch when `value` has a value, with `name` bound to it, or nothing where it is `_`: an optional pointer or slice that is not none, or an index ([4.7](#47-bounds-checked-indexing)) or range ([4.8](#48-slicerange-syntax)) that is in range. Otherwise it runs its `else` branch, if it has one. The binding has the plain type: a `*T` for a `?*T`, a `[]T` for a `?[]T`, the element for an index. With a variant pattern in the place of the name, `if let Grey(b) = c`, it tests an enum value for a variant instead ([Variant Patterns](#variant-patterns)). A chain of optional pointers is walked by a [`while let`](#while-let), or by the `loop` it stands for, whose `if let` leaves it at none:

<!-- spec:begin compile -->

```ents
type Node = (value: u32, next: ?*Node)

data nodes = mut [Node(1, none), Node(2, none)]

// The sum of the values of a list, up to the node whose next is none.
func total(p: ?*Node) -> (sum: u32) {
  sum = 0
  loop {
    if let n = p {              // n is a *Node: p was not none
      sum += n.value
      p = n.next
    } else {
      break
    }
  }
}

// Whether a and b are both indices of xs: _ binds no element
func both(xs: []u32, a: u32, b: u32) -> bool {
  if let _ = xs[a] {
    if let _ = xs[b] { return true }
  }
  return false
}

test "if let unwraps an optional pointer" {
  assert both(&[7, 8], 0, 1) && !both(&[7, 8], 1, 2)
  assert total(&nodes[0]) == 1
  nodes[0].next = &nodes[1]
  assert total(&nodes[0]) == 3
  assert total(none) == 0
}
```

<!-- spec:end -->

`if let` takes an expression that gives an optional (`?*T`, `?[]T`), an index, or any plain pointer or slice, which always has a value and is taken with no test ([Optional Types](#optional-types)): an index, an element's address and a range are taken whether they are proven or not ([4.7](#47-bounds-checked-indexing)). An index into a many-pointer, which has no length, is never checked, so `if let` and `??` on one, or on its element's address, are errors (see [Element Addresses and Writes](#element-addresses-and-writes)).

<!-- spec:begin compile -->

The binding is a variable of its own, seen in the first branch only, as a `let` in that branch is. Like the variables of a loop ([5.2](#52-loops)), it cannot have the name of a variable seen where it is written (a parameter, a `let`, or the variable of a loop or `if let` it is in), nor of a global, `def` or `data` block, nor of a nested function of its function, declared before or after it ([Nested Functions](#nested-functions)) (`'total' is already declared: an if let binding cannot reuse the name of a global`, `... of a data block`, `... of a def`). So it never hides a variable and never changes one. A function of the module has no value: a binding of its name hides the function in the first branch, and after the branch the name calls the function again (`value` below).

```ents
data cells = [7:u32, 8, 9]

func get(p: ?*u32) -> u32 {
  if let p = p {
    return p.*
  }
  return 0
}

func pick(i: u32) -> u32 {
  let v: u32 = 5
  if let v = cells[i] {
    return v
  }
  return v
}
```

```errors
'p' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 3:10)
'v' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 11:7)
```

After the branch the name is free again: another `if let` can bind it, to a value of another type, and so can a `let`.

```ents
data cells = [7:u32, 8, 9]
data names = ["ab", "cde"]

func fallback() -> u32 => 10

// The cell at i, or fallback() past the end.
func value(i: u32) -> u32 {
  if let fallback = cells[i] {
    return fallback                // the binding: the function is hidden here
  }
  return fallback()
}

func size(i: u32) -> u32 {
  let n: u32 = 0
  if let v = cells[i] {
    n += v
  }
  if let v = names[i] {
    n += v.len
  }
  let v: u32 = 100
  return n + v
}

test "an if let binding is a variable of its first branch" {
  assert size(1) == 111
  assert size(5) == 100
  assert value(1) == 8
  assert value(9) == 10
}
```

<!-- spec:end -->

It is an `if` in every other way: it can have `elif` and `else` branches, and with an `else` it's an expression whose branches widen to one type, all of them together as an `if`'s do ([5.1](#51-conditionals)). A condition in an `elif` narrows as one in any `if` does ([Ranged Integers](#ranged-integers)); the value of an `if let` is no condition, and narrows nothing.

<!-- spec:begin compile -->

```ents
data scores = [95, 87, 42]:*[3]i32

func score(i: u32, lenient: bool) -> i64 => if let s = scores[i] { s } elif lenient { 50 } else { -1 }

test "if let gives a value" {
  assert score(1, false) == 87
  assert score(7, true) == 50
  assert score(7, false) == -1
}
```

<!-- spec:end -->

An `elif let name = value` branch is an `if let` in the place of an `elif`: it is tried when the branches before it were not taken, and its value is evaluated only then. It takes the values an `if let` takes, with the same checks and messages, and runs its branch where the value has one, with `name` bound to it. The binding, and a `let` in that branch, are seen in that branch only, as the first branch's are; the name is free again in the branches after it. An `if` can have any number of `elif let` branches, before, after and among its `elif` branches, and an `else`; with the `else` it gives a value as any `if` does. It compiles as an `elif` does, to the test of an `if let` in the `else` of the branch before it.

<!-- spec:begin compile -->

```ents
type Node = (value: u32, next: ?*Node)

data nodes = [Node(1, none), Node(2, none)]
data cells = [7:u32, 8, 9]
data names = ["ab", "cde"]
global calls: u32 = 0

// The cell at i, else the length of the name at j plus 100, else 0.
func lookup(i: u32, j: u32) -> u32 {
  if let c = cells[i] {
    return c
  } elif let n = names[j] {
    return n.len + 100
  }
  return 0
}

// The value of a, else ten times b's, else 100 + i from 8 on, else the cell at i, else 0.
func first(a: ?*Node, b: ?*Node, i: u32) -> u32 =>
  if let n = a { n.value } elif let m = b { m.value * 10 } elif i >= 8 { 100 + i } elif let c = cells[i] { c } else { 0 }

// Two branches bind one name, and each declares a t of its own.
func measure(p: ?*u32, q: ?[]u8) -> u32 {
  if let v = p {
    let t = v.* as u64
    return t to u32
  } elif let v = q {
    let t = v.len
    return t + 1
  }
  return 0
}

// Counts its calls, and gives the first cell.
func bump() -> ?*u32 {
  calls += 1
  return &cells[0]
}

// bump() is called only when c is false.
func lazy(c: bool) -> u32 {
  if c { return 1 } elif let p = bump() { return p.* }
  return 0
}

test "elif let binds as an if let does" {
  assert lazy(true) == 1
  assert calls == 0
  assert lazy(false) == 7
  assert calls == 1
  assert measure(&cells[1], none) == 8
  assert measure(none, names[1]) == 4
  assert measure(none, none) == 0
  assert lookup(2, 0) == 9
  assert lookup(7, 1) == 103
  assert lookup(7, 5) == 0
  assert first(&nodes[0], &nodes[1], 0) == 1
  assert first(none, &nodes[1], 0) == 20
  assert first(none, none, 9) == 109
  assert first(none, none, 1) == 8
  assert first(none, none, 5) == 0
}
```

<!-- spec:end -->

#### Element Addresses and Writes

Writing `items[i] = v` into a `*[N]T` or a slice follows the same rules as reading: the index must be proven in range (a constant or a ranged index into a `*[N]T`, or one that a comparison says is below the length), or the write is an error, whatever the element is. A plain run-time index is `writing to an element needs an index known to be in range` (on a slice, `writing to an element of a slice needs its index checked`), also where a read of the element would be an optional, as `ps[i] = q` with a `*mut [4]*u8` and `i: u32` is; a ranged index whose range may pass `N` gets the message a read gets, `index type u32#5 may exceed *[4]u32 bounds`. A write through a many-pointer, `p[i] = v` with `p: [*]mut T`, is never checked (below). For an index that can't be proven, take the element's address: `&items[i]` on a slice or `*[N]T` is `?*T` (`?*mut T` on a `[]mut T` or a `*mut [N]T`), none when `i` is out of range, so the check is visible in the code. A ranged index whose bound may pass the length is such an index too: with `i: u32#8`, `&slots[i + 1]` into a `*mut [8]Slot` is a `?*mut Slot`, none for `i = 7`:

<!-- spec:begin compile -->

```ents
data buf = mut [0:u8; 4]

func put(s: []mut u8, i: u32, v: u8) -> bool {
  if let p = &s[i] {
    p.* = v
    return true
  }
  return false
}

test "a write at a run-time index goes through the element's address" {
  assert put(buf, 3, 9)
  assert !put(buf, 4, 9)
  assert buf[3] == 9
}
```

```ents
func put(s: []mut u8, i: u32, v: u8) {
  s[i] = v
}
```

```errors
writing to an element of a slice needs its index checked: use if let on its address (&s[i])
```

<!-- spec:end -->

The binding is the address, and `p.*` reads or writes the element. A binding is a name, with no `&` before it as in Rust: `if let &p = &s[i]` is a syntax error, `a binding takes no &: remove the & before 'p', then 'p.*' reads or writes what it points to`.

<!-- spec:begin compile -->

```ents
func put(s: []mut u8, i: u32, v: u8) {
  if let &p = &s[i] {
    p.* = v
  }
}
```

```errors
a binding takes no &: remove the & before 'p', then 'p.*' reads or writes what it points to
```

<!-- spec:end -->

With a proven index, `&items[i]` is a plain `*T`. The slice indexed can be computed, by a call or a `??`: `&pick(s)[0]` evaluates `pick(s)` once, then the index. A many-pointer (`[*]T`) has no length, so indexing it is never checked; casting to one is the explicit way to opt out. `if let` and `??` have nothing to check on its index, and are errors there, and on `&p[i]` (`if let has nothing to check here: [*]i32 has no length, so its index is never checked — index it directly`), unless its elements are optionals themselves. On a many-pointer `&p[i]` is a plain `*T` too, the address `i` elements on, also where a pointer is expected. A many-pointer to rows (`[*][M]T`) steps a row at a time, its rows laid out in place one after another ([Nesting](#nesting)), so there `&p[i]` is a `*[M]T`, the address `i * sizeof([M]T)` bytes on, and never a `**[M]T`:

<!-- spec:begin compile -->

```ents
data grid = [[1:i32, 2, 3], [4, 5, 6]]

func row(p: [*][3]i32, i: u32) -> *[3]i32 => &p[i]    // p + i * 12: the rows lie in place

test "a many-pointer to rows steps a row at a time" {
  let p = grid as [*][3]i32
  assert row(p, 1)[0] == 4
  assert (row(p, 1) as u32) - (p as u32) == 12
}
```

```ents
func table(p: [*][3]i32) -> **[3]i32 => &p[1]
```

```errors
cannot assign *[3]i32 to **[3]i32
```

<!-- spec:end -->

<!-- spec:begin compile -->

`&` takes the address of something in memory: a literal (which gets a constant cell in the data section, in parentheses or not: `&(8)` is `&8`, a `*i32`; a writable cell is a `data` written `mut`, [1.5](#the-mut-keyword-on-literals)), an element of an array, slice or many-pointer, or a value that lies in memory, a field of a struct a pointer points to or a part of one (`&p.pos` is a `*mut Vec2` when `p` is a `*mut Body`, [9.6](#fixed-arrays-in-place)). A constant expression of literals (numbers and the operators on them, with no read and no call) is a literal there too, laid out as the number it is: `&(1 << 40)` is `&1099511627776`, a cell of the `u64` a `*u64` wants, and with nothing to meet it doesn't fit the `i32` it defaults to. The cell of a literal is one for its place in the source, kept from one evaluation to the next ([1.5](#the-mut-keyword-on-literals)). A part of the literal only known when the program runs is stored into the cell there, each time the `&` is computed, in the order the parts are written: `&(y: f(), x: n)` for a `*Point` calls `f` and then fills in both fields. An array written out where a pointer to an array or a slice is wanted is laid out as that pointer's elements: `&[1, 2]` for a `*[2]i32` is two `i32`s, for a `[]u8` two bytes. A variable is held in registers and has none, whatever type is expected of `&x`:

```ents
func get(p: *i32) -> i32 => p.*

func third(p: [*]i32) -> i32 => get(&p[2])    // p + 8, the element's address
func cell() -> i32 => get(&5)                   // a cell holding 5
func value(x: i32) -> i32 => get(&x)
```

```errors
'x' has no address: a variable is held in registers
```

```ents
func pick(s: []mut u8) -> []mut u8 => s

func first(s: []mut u8) -> u8 {
  if let p = &pick(s)[0] {        // pick(s) once, then the check of 0
    p.* = 1
    return p.*
  }
  return 0
}

data buf = mut [0:u8; 4]

test "& of an element of a computed slice" {
  assert first(buf) == 1
  assert buf[0] == 1
  assert first(buf[..0]) == 0
}

func wide(p: *u64) -> u64 => p.*

test "& of a constant expression of literals" {
  assert wide(&(1 << 40)) == 1099511627776
}
```

<!-- spec:end -->

Write `&` only before a literal, an element, or a value that lies in memory. A pointer, a slice, a many-pointer or an optional one that has no place in memory is already an address and lies in no cell: `&` before one is an error (`'p' is already a pointer (*i32): drop the &`), whatever it is (a variable, a parameter, a global, a `data` name, a call's result, a method call's, a cast, a number cast to one, `(4096 as *u32)`, an `if` or a `??`), also in an instance of a generic whose type parameter is a pointer. One that lies in memory has an address as any value there has: `&n.next`, with `n` a `*Node` and `next` a `*Node` field, is the `**Node` where that field is, `&b.items` with `items` a `[]u8` field is a `*[]u8`, and `&ptrs[i]` with `ptrs` a `[*]*i32` is a `**i32`. That is the field's address, not the pointer the field holds, which is `n.next`: `(&n.next) as u32` is `n` plus the field's offset, and the address is a plain `*?*Node` whatever `next` holds. The length and the address in a slice are parts of one value, with no address of their own: `&b.items.len` and `&b.items.ptr` are errors. The address of a place is the same wherever it is given, also to a function whose name others share, to a generic function, and as a method's receiver, `(&b.pos).len2()`. A row of a fixed array of arrays that lies in memory, a field `tiles: [3][4]u8` of a struct a pointer `m` points to, lies in memory too, and the `*[M]T` it is read as is its address: `&m.tiles[1]` is that `*[4]u8` ([Fixed Arrays in Place](#fixed-arrays-in-place)). An element of a `*[!]T` is given no address, as it is not indexed (`cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)`): `let s = cstr(z)` and then `&s[i]`. A string is already its address, so `&` before one is that address: `let p = &"abc"` is the string's own constant `*[3]u8` ([String Literals](#string-literals)), not a writable copy (write `mut "abc"` for that), and `&"abc"` given for a `*[3]u8` or a `[]u8` is the string as `"abc"` is. A cast binds tighter than `&` ([Precedence](#precedence)): `&p[1] as [*]u8` is `&(p[1] as [*]u8)`, which a cast to a pointer makes an error, and `&p[1] as u32` is `&` before a number, which has no address. Where what is cast has an address (an element, or a value that lies in memory) and the cast is not in parentheses, the error that refuses the `&`, or the cast where it is refused itself, says what was meant: `'p[1] as [*]u8' is already a pointer ([*]u8): drop the & (a cast binds tighter than &: for the address of p[1], write (&p[1]) as [*]u8)`, `& requires a literal, a value in memory, or an element of an array, slice or many-pointer (a cast binds tighter than &: ...)`, and, for `&base[k] as u32` with `base` a `[*]Pt`, `cannot cast Pt to u32 (a cast binds tighter than &: for the address of base[k], write (&base[k]) as u32)`. Nothing more is said of that `&`: its value is taken to be the cast's. Write `(&p[1]) as [*]u8`. Of a cast of a variable held in registers (`&s.x as *u8` with `s` a `let` of a struct) only the `&` is refused, since `(&s.x) as *u8` has no address either.

<!-- spec:begin compile -->

```ents
type Node = (val: i32, next: ?*Node)
type Map = (n: u32, tiles: [3][4]u8)

data first: *mut Node = mut (1, none)
data second: *mut Node = mut (2, none)
data map: *Map = (0, [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]])

// Where n keeps its successor
func link(n: *mut Node) -> *mut ?*Node => &n.next
func row(m: *Map) -> *[4]u8 => &m.tiles[1]        // the row's address
func at(n: *Node) -> u32 => (&n.next) as u32      // the field's address, n + 4
func last(n: *Node) -> bool => n.next == none     // what the field holds

test "a pointer that lies in memory has an address" {
  let slot = link(first)
  slot.* = second
  assert (first.next ?? first).val == 2
  assert (slot as u32) == (first as u32) + 4
  assert at(first) == (first as u32) + 4 && at(first) != (second as u32)
  assert !last(first) && last(second)
  assert row(map)[2] == 7 && (row(map) as u32) == (map as u32) + 8
}
```

```ents
type Pt = (x: i32, y: i32)
type Body = (id: u32, pos: Pt, row: [4]u8, next: ?*Body)

data b: *mut Body = mut (7, (3, 4), [1, 1, 1, 1], none)

func pick_i(p: *i32) -> u32 => 1
func pick_u(p: *u32) -> u32 => 2
func pick_n(p: *?*Body) -> u32 => 3
func id(comptime T: type, x: T) -> T => x
func len2(p: *Pt) -> i32 => p.x * p.x + p.y * p.y

test "an address is the same wherever it is given" {
  assert pick_i(&b.pos.x) == 1 && pick_u(&b.id) == 2 && pick_n(&b.next) == 3
  assert pick_u(&(b as *u32).*) == 2
  assert (id(&b.row) as u32) == (b as u32) + 12
  assert (id(&b.next) as u32) == (b as u32) + 16
  assert (&b.pos).len2() == 25
}
```

```ents
type Pt = (x: i32, y: i32)

data buf = [1:u8, 2, 3]
global where: *i32 = 16 as *i32

func get(p: *i32) -> i32 => p.*
func id(p: *i32) -> *i32 => p
func again(p: *i32) -> i32 => get(&p)
func called(p: *i32) -> i32 => get(&id(p))
func method(p: *i32) -> i32 => get(&p.id())
func size(s: []u8) -> u32 => (&s).len
func maybe(o: ?*i32) -> ?*i32 => &o
func global_() -> i32 => get(&where)
func data_() -> *[3]u8 => &buf
func either(c: bool, p: *i32, q: *i32) -> i32 => get(&(if c { p } else { q }))
func or(o: ?*i32, q: *i32) -> i32 => get(&(o ?? q))
func number() -> u32 => (&(4096 as *u32)) as u32
func at(base: [*]u32, k: u32) -> [*]Pt => &base[k] as [*]Pt
func head(z: *[!]u8) -> ?*u8 => &z[0]
func bytes(p: [*]u32) -> [*]u8 => &p[1] as [*]u8
func refused(base: [*]Pt, k: u32) -> u32 => &base[k] as u32
func word(p: [*]u32) -> u32 => &p[1] as u32
func held(a: i32) -> u32 {
  let s: Pt = (a, 2)
  return (&s.x as *u8) as u32
}
```

```errors
'p' is already a pointer (*i32): drop the &
'id(p)' is already a pointer (*i32): drop the &
'p.id()' is already a pointer (*i32): drop the &
's' is already a pointer ([]u8): drop the &
'o' is already a pointer (?*i32): drop the &
'where' is already a pointer (*i32): drop the &
'buf' is already a pointer (*[3]u8): drop the &
'(if c { p } else { q })' is already a pointer (*i32): drop the &
'(o ?? q)' is already a pointer (*i32): drop the &
'(4096 as *u32)' is already a pointer (*u32): drop the &
'base[k] as [*]Pt' is already a pointer ([*]Pt): drop the & (a cast binds tighter than &: for the address of base[k], write (&base[k]) as [*]Pt)
cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)
'p[1] as [*]u8' is already a pointer ([*]u8): drop the & (a cast binds tighter than &: for the address of p[1], write (&p[1]) as [*]u8)
cannot cast Pt to u32 (a cast binds tighter than &: for the address of base[k], write (&base[k]) as u32)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer (a cast binds tighter than &: for the address of p[1], write (&p[1]) as u32)
's.x as *u8' is already a pointer (*u8): drop the &
```

<!-- spec:end -->

### 4.8 Slice/Range Syntax

A range makes a slice over part of an array or slice, with no copying. It is written only in brackets after the value it ranges over; `a..b` alone is no value (a counted loop is `for i in n`, [5.2](#52-loops)):

| Form | Elements |
|------|----------|
| `xs[a..b]` | from index `a` up to, not including, `b`: `b - a` of them |
| `xs[a..]` | from `a` to the end |
| `xs[..b]` | the first `b` |
| `xs[..]` | all of them, as a slice |

A range is taken of a slice, a pointer to an array `*[N]T`, and a many-pointer `[*]T`. A `*[!]T` takes none (`cannot take a range of *[!]u8: make it a slice with cstr(z)`): range the slice made from one instead, `cstr(z)[1..]`.

Ranges follow the same bounds rules as indexing. A bound is an integer as an index is, of at most 32 bits, signed or not (`a range bound must be an integer of at most 32 bits, not i64`), and a negative one is out of range as a negative index is: `xs[a..b]` with `a = -1` is none, and on a `*[N]T` a negative constant bound is an error (`range -1..2 is out of bounds for *[4]i32`).

- Where the start is known to be at most the end, and the end at most the length, the range is proven: a `[]T`, with no check. A start not written is 0, and an end not written is the length. One number is known to be at most another where the two are the same sum, where a comparison said so ([Two values](#ranged-integers)), or where the most the one can be is at most the least the other can: a constant is itself, its type or a comparison with a constant says the most of a value, and a comparison with a constant the least, which is else 0. And a bound that is a constant away from a sum, and cannot have wrapped, is on that side of it ([A sum that cannot wrap](#ranged-integers)): `x - K` is at most what `x` is, where `x` is at least `K`, and `x + K` at least what `x` is, where `x` is at most 4294967295 - `K`. So, with `arr` a `*[16]u8` and `s` a slice:
  - `arr[2..8]`, `s[..]`, `arr[..i]` and `arr[i..]` with `i: u32#17`, and `arr[i..4]` with `i: u32#5`, are proven (empty where `i` is the end), and `arr[1..i]` is not, as `i` may be 0;
  - `arr[i..j]` with both `u32#17` is proven after `assert i <= j`, `s[a..b]` after `assert a <= b && b <= s.len`, `s[a..]` after `assert a <= s.len`, `s[..4]` after `assert s.len >= 4`, and `s[a..8]` after `assert a <= 8 && 8 <= s.len`;
  - `s[..s.len - 1]` is proven after `assert s.len > 0`, `s[a - 1..b]` after `assert a > 0 && a <= b && b <= s.len`, `arr[i..i + 4]` with `i: u32#13`, and `s[a..a + 4]` after `assert a <= 1000 && a + 4 <= s.len`.
- On a `*[N]T`, constant bounds that don't fit are an error (`four[3..1]` is `range 3..1 is out of bounds for *[4]i32`). A bound with a range that does not prove it is no error, as it is for an index: the range is then an optional, as below (`four[..i]` with `i: u32#6` on a `*[4]i32` is a `?[]i32`).
- Anything else is an optional `?[]T`, none unless `start <= end <= len`, checked at runtime: `s[i..] ?? ""` or `if let rest = s[i..] { ... }`. A range assigned to or copied from in a range assignment is the exception: it is checked where the assignment runs, and traps ([Filling and Copying](#filling-and-copying)). On a slice, constant bounds are not checked when the program is compiled: `s[3..1]` is accepted and is none when it runs.
- A many-pointer (`[*]T`) has no length, so its ranges are unchecked and need an end: `p[0..n]` or `p[..n]` (`a range on a many-pointer needs an end: it has no length`).

A range of a `*mut [N]T` or `[]mut T` is a `[]mut T`. A proven range is a `[]T` wherever it is written, so a `let` with no type that is given one makes a variable that holds no none, and so does one given a tuple with the range in it, or the result of a generic called with it. To assign it a range that may be none later, write the type, `let r: ?[]T = xs[a..b]`:

<!-- spec:begin compile -->

```ents
data row = mut [0:u8; 16]

func last(a: u32, b: u32, c: u32) -> u32 {
  assert a <= b && b <= row.len
  let r: ?[]mut u8 = row[a..b]
  r = row[c..b]
  return (r ?? []).len
}
func part(s: []u8, a: u32, b: u32) -> []u8 {
  return "" when a > b || b > s.len
  return s[a..b]                                    // both comparisons are false here: proven
}

test "a proven range where one may be none" {
  assert last(1, 5, 2) == 3 && last(1, 5, 9) == 0
  assert part("hello", 1, 3).len == 2 && part("hello", 1, 9).len == 0
}
```

```ents
data row = mut [0:u8; 16]

func last(a: u32, b: u32, c: u32) -> u32 {
  assert a <= b && b <= row.len
  let r = row[a..b]
  r = row[c..b]
  return r.len
}
```

```errors
for one that may be none, write let r: ?[]mut u8 = ...
```

<!-- spec:end -->

**A proven range starts where its start computes.** A range that needs no test, a `[]T`, is two values and nothing more: the address of what it is taken of plus the bytes of its start, and its end minus its start. That is so for a slice, a `*[N]T` and a many-pointer alike, and the address wraps at 32 bits as the pointer arithmetic `p + a` does. So `row[from..end]`, proven, is `(row.ptr + from, end - from)`, the pair written by hand, and with `a` and `n` of 32 bits `w[a..a + n]` of a many-pointer is `(w + a)[..n]`: the same slice, and in a release build the same code ([4.6](#46-pointer-operations)); a debug build may hold `w + a` in a local for one and not the other. With narrower ones, `a, n: u8`, they differ: `a + n` wraps at 256 first, and the end can then be before the start.

An empty proven range is where that address is, also where it is 0. There are two such ranges: an empty range of the empty slice `(0, 0)`, and an empty range at the end of something that ends at the last byte of a memory of 4 GiB, whose start, 2³², wraps to 0. Each is the empty slice `(0, 0)`, which is a `[]T` as any other: a loop over it has no pass, its `.len` is 0, and `if let`, `??` and `== none` take it as there, as they take every plain slice ([Plain types and 0](#optional-types)). Given for a `?[]T` (a `let` or a result of that type, an argument, a field) it is none, as every plain slice at address 0 is ([Optional Types](#optional-types)).

**A checked range chooses the address of an empty one.** A range tested when it runs is a `?[]T`, where the address 0 is none, so a range that fits must not be there. An empty one that fits and would start at address 0 starts at address 8 instead where its start is 0, an empty range of the empty slice `(0, 0)`: that is the end of the null page ([9.0](#90-data-layout)), which lies in memory. Where its start is not 0, the end of something that ends at the last byte of memory, it starts at `0xFFFFFFFF`. So a checked range that fits is never none: with `n` not known to fit, `(s[..n] ?? "x").len` is 0 for an empty `s` and `n` 0. These two addresses are chosen nowhere else. A range tested where it is read, by `if let`, `??` or a comparison with `none`, is there where it fits: that is one test, and its address is not asked. (A slice with elements is never at address 0, as no plain pointer is. One that a program states there, or past the end of the 4 GiB, is ranged as any other, but a range of it that starts at 0 is none once it is held in a `?[]T`.)

So what is known of the bounds decides what is tested, and where an empty range at one of those two places starts: `s[a..]` of the empty slice `(0, 0)` with `a` 0 is at address 8 where `a` is tested and at 0 after `assert a <= s.len`. Read where it is written, it is there either way. Kept in a `?[]T` first, the tested one is there and the proven one is none: to keep an empty range apart from none, test it where it is read, or keep it as a `[]T`.

Where nothing can see where an empty checked range starts, it starts where its start computes too, with neither address chosen: in a `for` over `r ?? d`; in its `.len`; and in a variable that a `let` or an `if let` gives it, where the code that sees the variable only loops over it, reads its `.len` (assigning it is another matter) or indexes it. A loop over a range goes from its start to its end, and makes no slice ([Elements](#elements)). So a loop over a range costs what the same loop over the bounds does, written by hand. A fill or copy makes no optional, whether its range is proven or tested where the assignment runs ([Filling and Copying](#filling-and-copying)): it is the `memory.fill` or `memory.copy` at the address the start computes, of the range's count, so an empty one writes nothing, and traps only where those instructions do, at an address past the end of memory.

<!-- spec:begin compile -->

```ents
export memory

func part(row: []u8, from: u32, end: u32) -> []u8 {
  assert from <= end && end <= row.len
  return row[from..end]                       // proven: the pair
}
func by_hand(row: []u8, from: u32, end: u32) -> []u8 {
  assert from <= end && end <= row.len
  return (row.ptr + from, end - from)
}
func clear(row: []mut u8, from: u32, end: u32) {
  assert from <= end && end <= row.len
  row[from..end] = 0                          // proven: the fill alone
}
func wipe(row: []mut u8, from: u32, end: u32) {
  row[from..end] = 0                          // tested, and trapped on: no optional, no address chosen
}
func checked(row: []u8, from: u32, end: u32) -> ?[]u8 => row[from..end]

func gone(r: ?[]u8) -> bool => r == none
func empty() -> []u8 => ((1 as [*]u8) - 1, 0)           // the empty slice (0, 0)
func kept(s: []u8, a: u32) -> ?[]u8 {
  assert a <= s.len
  return s[a..]                                         // proven: a plain slice, given for a ?[]u8
}

test "an empty proven range is where its start computes, and a checked one is never none" {
  let s = empty()
  let n: u32 = 0
  assert part(s, n, n).ptr as u32 == 0                  // the empty slice (0, 0)
  assert part("hello", 5, 5).len == 0 && part("hello", 1, 3).len == 2
  assert !gone(checked(s, n, n))                        // tested: it fits, so it is there,
  assert (checked(s, n, n) ?? "x").ptr as u32 == 8      // at the end of the null page
  assert gone(checked(s, 1, 0))
  assert gone(kept(s, n)) && !gone(kept("hello", 5))    // (0, 0) is none in a ?[]u8, as s is
  assert gone(s)
  assert !(s[n..] == none) && (s[n..] ?? "x").len == 0  // read where it is written, it is there
  let passes = 0
  for _ in part(s, n, n) { passes += 1 }
  assert passes == 0
}
```

```wat
(func $part (param $row_ptr i32) (param $row_len i32) (param $from i32) (param $end i32) (result i32 i32)
  (if (i32.eqz (if (result i32) (i32.le_u (local.get $from) (local.get $end))
                 (then (i32.le_u (local.get $end) (local.get $row_len))) (else (i32.const 0))))
    (then (unreachable)))
  (i32.add (local.get $row_ptr) (local.get $from)) (i32.sub (local.get $end) (local.get $from)))
(func $by_hand (param $row_ptr i32) (param $row_len i32) (param $from i32) (param $end i32) (result i32 i32)
  (if (i32.eqz (if (result i32) (i32.le_u (local.get $from) (local.get $end))
                 (then (i32.le_u (local.get $end) (local.get $row_len))) (else (i32.const 0))))
    (then (unreachable)))
  (i32.add (local.get $row_ptr) (local.get $from)) (i32.sub (local.get $end) (local.get $from)))
(func $clear (param $row_ptr i32) (param $row_len i32) (param $from i32) (param $end i32)
  (local $__bulk_n_398 i32)
  (if (i32.eqz (if (result i32) (i32.le_u (local.get $from) (local.get $end))
                 (then (i32.le_u (local.get $end) (local.get $row_len))) (else (i32.const 0))))
    (then (unreachable)))
  (local.set $__bulk_n_398 (i32.sub (local.get $end) (local.get $from)))
  (memory.fill (i32.add (local.get $row_ptr) (local.get $from)) (i32.const 0) (local.get $__bulk_n_398)))
(func $wipe (param $row_ptr i32) (param $row_len i32) (param $from i32) (param $end i32)
  (local $__bulk_n_520 i32)
  (local.set $__bulk_n_520 (i32.sub (local.get $end) (local.get $from)))
  (if (i32.eqz (i32.and (i32.le_u (local.get $from) (local.get $end)) (i32.le_u (local.get $end) (local.get $row_len))))
    (then (unreachable)))
  (memory.fill (i32.add (local.get $row_ptr) (local.get $from)) (i32.const 0) (local.get $__bulk_n_520)))
(func $checked (param $row_ptr i32) (param $row_len i32) (param $from i32) (param $end i32) (result i32 i32)
  (if (result i32 i32)
      (i32.and (i32.le_u (local.get $from) (local.get $end)) (i32.le_u (local.get $end) (local.get $row_len)))
    (then
      (select (select (i32.const -1) (i32.const 8) (local.get $from))
              (i32.add (local.get $row_ptr) (local.get $from))
              (i32.eqz (i32.or (i32.add (local.get $row_ptr) (local.get $from)) (i32.sub (local.get $end) (local.get $from)))))
      (i32.sub (local.get $end) (local.get $from)))
    (else (i32.const 0) (i32.const 0))))
```

<!-- spec:end -->

Elements with no size are kept out of memory, so that each element of a slice has an address of its own: a slice, a many-pointer or a pointer to an array of a type of no size (`()`, `[0]u8`) is an error (`[]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own`), and so is a literal laid out in memory whose elements have none, whose type is inferred (`data a = [(), ()]`, `&[(), ()]`), where an array held by value is not (`let v = [(), ()]`).

<!-- spec:begin compile -->

```ents
data bytes = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]

func head(n: u32#9) -> []u8 => bytes[..n]                  // n <= 8 < 16: proven
func tail(i: u32#17) -> []u8 => bytes[i..]                 // i <= 16: proven
func span4(i: u32#4, j: u32#4) -> u32 => (bytes[i..j] ?? "").len   // j may be below i
func rest(s: []u8, i: u32) -> []u8 => s[i..] ?? ""
func span(p: [*]u8, n: u32) -> []u8 => p[0..n]             // unchecked

test "ranges" {
  assert bytes[2..8].len == 6
  assert bytes[8..].len == 8
  assert bytes[..4].len == 4
  assert bytes[..].len == 16
  assert head(3).len == 3
  assert rest("hello", 2).len == 3
  assert rest("hello", 9).len == 0
  assert span(bytes, 5).len == 5
  assert tail(16).len == 0
  assert span4(1, 3) == 2 && span4(3, 1) == 0
}
```

```ents
data four = [1, 2, 3, 4]

func before() -> u32 => four[-1..2].len
func tail(p: [*]u8) -> []u8 => p[2..]
```

```errors
range -1..2 is out of bounds for *[4]i32
a range on a many-pointer needs an end: it has no length
```

<!-- spec:end -->

#### Filling and Copying

Assigning to a range fills it or copies into it: `buffer[..] = 0` gives every element the value, and `cv[0..8] = hs[0..8]` copies 8 elements. A range takes `=` only: `buf[0..4] += 1` is `a range can only be assigned with =`.

What is assigned says which. A value that can be assigned to one element is a fill, whatever the element is, and even where it is an array of elements as well (a `Node` of `type Node = *[2]Node`): a number, a struct (`points[0..n] = origin`), a slice (`names[0..3] = "?"` makes each of three `[]u8` the same one-byte string), a pointer, and in an array of arrays a row, copied into each row of the range. A number fills no pointers: where the elements are plain pointers, a number is refused as their fill, as it is in an assignment of one ([An address from a number](#25-pointer-types)). On an array of arrays it is the rows' elements that were meant, so `board[..] = 0` on a `*mut [2][3]i32` is `a fill of board's rows takes a row, [3]i32, not a number: to fill each row, write for i in board.len { board[i][..] = 0 }`; on another array of pointers it is `a fill of pointers takes a pointer, not a number: a plain pointer is never 0: use ?*[4]u8 with none, or a real address such as a data cell`, and the cast is the way to write one. An optional pointer takes `0` as its none. Anything else is the elements to copy: a slice or a pointer to an array of the element type, or of a type whose values pass for it with their bytes as they are (a `[]T` copied into a range of `?[]T`s, a `*mut T` into `*T`s, a `u8#4` into `u8`s: still one `memory.copy`; a `u8` into `u32`s widens each, and is refused; each part has to lie where it does in the other, of the same type, so a `(u32#256, u8)` is not copied into `(u8, u32#256)`s, though each passes for the other and both are five bytes), an array literal (`buf[0..2] = [1, 2]`, laid out as the range's elements are), an array that is part of a value in memory (`buf[..] = p.items`), copied from where it lies, or an array held in registers, which is stored element by element. An array of arrays copies its rows' elements: `board[..] = grid` with both `*[2][3]i32` copies six. A value that is neither is refused as the one it was meant as: a value of the element type as written as a fill (`fill value: cannot assign int(0) to Pt: a fill takes a Pt, such as (0, 0)`: a struct's zero is the literal of its zeros, which is one `memory.fill` all the same), anything else as a copy (`cannot copy []u8 into a range of []i32`).

A fill of bytes, or of zeros of any element (a struct of zeros, a wide integer 0, none for an optional slice), is one `memory.fill`; any other fill computes the value once and stores it into each element in a loop, the one `for i in n { p[i] = v }` is, where an element's parts are stored one by one. A copy is one `memory.copy`, or the stores of an array held in registers. Either can write the padding of an element ([11.4](#114-memory-access)).

The bounds of a range that is assigned to, or copied from, can be known only at run time. Where they are not proven as for a range that is read (constant, ranged or compared bounds, the whole of a slice `s[..]`, any range of a many-pointer), the range is not an optional: it is checked when the assignment runs, `start <= end <= len`, and a range that does not fit traps (`unreachable`) before anything is written. A copy's two lengths must be equal: where both are known when the program is compiled, a difference is an error (`cannot copy 3 elements into a range of 4`); otherwise they are compared when it runs, and a difference traps, before anything is written. Two lengths that are the same sum are not compared. The length of a range is its end minus its start, and an expression made of `+`, `-`, a product with a constant and the casts between 32-bit integers is a sum of values, each with a constant factor, and a constant. So `d[at..at + s.len] = s` is one length, `s.len`, and `t[at..n - 1] = b[at + 1..n]` is `n - at - 1` on both sides. Sums are the same however they are written, and whatever they wrap to. Arithmetic on narrower numbers, which wraps at their own width, makes no sum. A value is a variable or a part of one, the `len` of a slice, or a field or an element in memory, and it is one value up to the first thing that could write it: for a variable its assignment, as for a narrowing ([Ranged Integers](#ranged-integers)), and for what lies in memory any write to memory and any call. A global is one value only within a statement, where nothing in the statement assigns or calls: to use it longer, copy it to a local first, as for a narrowing. A variable a `let` or an assignment gives a sum is that sum, as long as neither is written: after `let end = at + s.len`, `d[at..end] = s` compares nothing. This proves lengths equal, and never that a range fits: `at + n` can wrap to less than `at`, so only a comparison of the two says which is larger ([Two values](#ranged-integers)).

An array has at most 4294967295 bytes ([2.4](#24-fixed-arrays-value-type)), and a fill or copy moves the bytes its count of elements takes: a range of a constant length that is more, destination or source, is an error (`d[..1073741824] = 0` on a `[*]mut u32` is `a range of 1073741824 u32 is 4294967296 bytes, more than memory holds`), and a count known only at run time, of elements wider than a byte, is tested when it runs, and traps before anything is written where its bytes would not fit in 32 bits (above 2^32 / size - 1 elements), unless it is known to be no more. Four things say so: the length of the `*[N]T` it is a range of or copies; the length of a slice of elements as wide; the range of its end ([Ranged Integers](#ranged-integers)) where the start is known to be at most the end; and a comparison of the count, or of such an end, with a constant ([Two values](#ranged-integers)): `p[..n]` after `assert n <= 100`. A ranged parameter `n: u32#8`, `k & 7`, a field `players: u32#8` read through a pointer and a loop's `i` all bound it, and so does a `u16` end's width, and the fill or copy is then the one `memory.fill` or `memory.copy`, with no test. A fill or copy that ran is such a comparison, as its count was tested or known: `a[..n] = 0` and then `b[..n] = 0` test `n` once, as long as nothing has written `n` between them. A range is a fact the compiler trusts, here as where it proves an index: a value outside its range reaches a ranged place only through a cast, or from the host, which is where the program takes it on trust ([Ranged Integers](#ranged-integers)). A slice is a view of memory that is there, so its bytes are fewer than 2^32, and nothing tests a count that is the length of one or of a range of one: `d[..] = 0` on a `[]mut u32`, `p[..s.len] = 0` and `p[at..at + s.len] = s` are the one instruction. Whoever states a slice's length vouches for that ([9.4](#94-slice-construction)). Nothing else bounds a count: `p[..n]` of a many-pointer is tested with a plain `n`, and the end alone does not bound `p[i..n]`, whose start can pass it. So `d[..] = s` copies a slice into a slice of the same length, and `buf[i..i + n] = s[j..j + n]` copies `n` elements between any two places that hold them.

Both sides are evaluated, the destination's address and bounds first, before any check runs. A length of zero writes nothing. The source and the destination may overlap, in one array or two views of the same memory: the copy is `memory.copy`, which gives the destination what the source held before the copy, as `memmove` does. The source has to be there: a value whose type is optional, such as a `?[]u8` or `?*[2]u8` variable, is `the source may be none: resolve it with ?? or if let first`. And it says how much it holds: a many-pointer `s` by itself is `[*]u8 has no length to copy: copy a range of it, s[..n]`. Parentheses around the source change none of this.

<!-- spec:begin compile -->

```ents
data hs = [1:u32, 2, 3, 4, 5, 6, 7, 8]
data iv = [9:u32, 10, 11, 12, 13, 14, 15, 16]
data cv = mut [0:u32; 16]

func load() {
  cv[..] = 0                    // fill: every element gets the value
  cv[0..8] = hs[0..8]           // copy 8 elements
  cv[8..16] = iv                // a *[8]u32 copies all of its elements
}

func mark(n: u32#17) {
  cv[..n] = 7                   // a fill of a run-time length
}

type Pt = (x: i32, y: i32)

data pts = [Pt(1, 2), Pt(3, 4)]
data lines = mut [none:?[]Pt; 4]

func keep(ropes: [][]Pt) {
  lines[0..ropes.len] = ropes   // each []Pt is a ?[]Pt with the same bytes
}

test "a range assignment fills or copies" {
  keep(&[pts[..], pts[1..]])
  assert lines[2] == none
  if let line = lines[1] { assert line.len == 1 } else { assert false }
  load()
  assert cv[0] == 1 && cv[7] == 8 && cv[8] == 9 && cv[15] == 16
  mark(2)
  assert cv[1] == 7 && cv[2] == 3
}
```

```ents
data buf = mut [0:u8; 8]

func copy(d: []mut u8, s: []u8) { d[..] = s }                 // traps where the lengths differ
func clear(d: []mut u8, n: u32) { d[..n] = 0 }                 // traps where n is past d's end
func part(s: []u8, i: u32) { buf[0..4] = s[i..i + 4] }         // traps where s has no 4 bytes at i
func shift() { buf[0..6] = buf[2..8] }                         // overlapping: as memmove

test "run-time bounds are checked where the range is written" {
  copy(buf, "abcdefgh")
  assert buf[7] == 'h'
  part("0123456789", 3)
  assert buf[0] == '3' && buf[3] == '6' && buf[4] == 'e'
  shift()
  assert buf[0] == '5' && buf[5] == 'h' && buf[6] == 'g'
  clear(buf, 0)                                                 // a zero length writes nothing
  assert buf[0] == '5'
}
```

A count bounded below the limit is not tested. Each `Lord` is 8 bytes, so a count above 536870911 would pass 32 bits:

```ents
type Lord = (a: i32, b: i32)
type Header = (players: u32#8, turn: u32)

func clear(all: [*]mut Lord, n: u32#8) { all[..n] = (0, 0) }           // at most 7 * 8 bytes
func reset(all: [*]mut Lord, h: *Header) { all[..h.players] = (0, 0) }  // the field's range
func wipe(all: [*]mut Lord, n: u32) { all[..n] = (0, 0) }               // tested
```

```wat
(func $clear (param $all i32) (param $n i32)
  (memory.fill (local.get $all) (i32.const 0) (i32.mul (local.get $n) (i32.const 8))))
(func $reset (param $all i32) (param $h i32)
  (local $__sl_b_209 i32)
  (local.set $__sl_b_209 (i32.load (local.get $h)))
  (memory.fill (local.get $all) (i32.const 0) (i32.mul (local.get $__sl_b_209) (i32.const 8))))
(func $wipe (param $all i32) (param $n i32)
  (if (i32.shr_u (local.get $n) (i32.const 29)) (then (unreachable)))
  (memory.fill (local.get $all) (i32.const 0) (i32.mul (local.get $n) (i32.const 8))))
```

A fill with a value that is no one byte is a loop, after the same test:

```ents
func sevens(p: [*]mut u32, n: u32) { p[..n] = 7 }
func eights(p: *mut [16]u32) { p[..] = 8 }
```

```wat
(func $sevens (param $p i32) (param $n i32)
  (local $__bulk_p_37 i32)
  (local $__bulk_n_37 i32)
  (local.set $__bulk_p_37 (local.get $p))
  (local.set $__bulk_n_37 (local.get $n))
  (if (i32.shr_u (local.get $__bulk_n_37) (i32.const 30)) (then (unreachable)))
  (if (local.get $__bulk_n_37) (then
    (loop $__fill_next_37
      (i32.store (local.get $__bulk_p_37) (i32.const 7))
      (local.set $__bulk_p_37 (i32.add (local.get $__bulk_p_37) (i32.const 4)))
      (br_if $__fill_next_37 (local.tee $__bulk_n_37 (i32.sub (local.get $__bulk_n_37) (i32.const 1))))))))
(func $eights (param $p i32)
  (local $__bulk_n_81 i32)
  (local.set $__bulk_n_81 (i32.const 0))
  (loop $__fill_next_81
    (i32.store (i32.add (local.get $p) (i32.mul (local.get $__bulk_n_81) (i32.const 4))) (i32.const 8))
    (br_if $__fill_next_81 (i32.lt_u (local.tee $__bulk_n_81 (i32.add (local.get $__bulk_n_81) (i32.const 1))) (i32.const 16)))))
```

A count tested once is not tested again while it is the same. A count that is a slice's length is not tested, and two lengths that are one sum are not compared:

```ents
func twice(a: [*]mut u32, b: [*]mut u32, n: u32) {
  a[..n] = 0                    // tested
  b[..n] = 0                    // n, unchanged since, is not tested again
}
func put(p: [*]mut u32, at: u32, s: []u32) {
  p[at..at + s.len] = s         // one length: nothing compared
}
func drop(p: [*]mut u8, at: u32, n: u32) {
  p[at..n - 1] = p[at + 1..n]   // n - at - 1 bytes on both sides
}
```

```wat
(func $twice (param $a i32) (param $b i32) (param $n i32)
  (if (i32.shr_u (local.get $n) (i32.const 30)) (then (unreachable)))
  (memory.fill (local.get $a) (i32.const 0) (i32.mul (local.get $n) (i32.const 4)))
  (memory.fill (local.get $b) (i32.const 0) (i32.mul (local.get $n) (i32.const 4))))
(func $put (param $p i32) (param $at i32) (param $s_ptr i32) (param $s_len i32)
  (memory.copy (i32.add (local.get $p) (i32.mul (local.get $at) (i32.const 4))) (local.get $s_ptr)
               (i32.mul (local.get $s_len) (i32.const 4))))
(func $drop (param $p i32) (param $at i32) (param $n i32)
  (local $__sl_a_341 i32)
  (local $__bulk_n_326 i32)
  (local $__sl_b_326 i32)
  (local.set $__sl_b_326 (i32.sub (local.get $n) (i32.const 1)))
  (local.set $__bulk_n_326 (i32.sub (local.get $__sl_b_326) (local.get $at)))
  (local.set $__sl_a_341 (i32.add (local.get $at) (i32.const 1)))
  (memory.copy (i32.add (local.get $p) (local.get $at)) (i32.add (local.get $p) (local.get $__sl_a_341))
               (local.get $__bulk_n_326)))
```

```ents
data buf = mut [0:u8; 8]

func whole(s: ?[]u8) { buf[..] = s }
func short() { buf[0..4] = ("abc") }
func endless(s: [*]u8) { buf[..] = s }
func huge(d: [*]mut u32, s: [*]u32) { d[..1073741824] = s[..1073741824] }
```

```errors
the source may be none: resolve it with ?? or if let first
cannot copy 3 elements into a range of 4
[*]u8 has no length to copy: copy a range of it, s[..n]
a range of 1073741824 u32 is 4294967296 bytes, more than memory holds
```

```ents
data board: *mut [2][3]i32 = mut [[1, 2, 3], [4, 5, 6]]
data names: *mut [2]*[4]u8 = mut ["abcd", "efgh"]

func wipe() { board[..] = 0 }
func wipe_rows() { for i in board.len { board[i][..] = 0 } }
func forget() { names[..] = 0 }
```

```errors
a fill of board's rows takes a row, [3]i32, not a number: to fill each row, write for i in board.len { board[i][..] = 0 }
a fill of pointers takes a pointer, not a number: a plain pointer is never 0: use ?*[4]u8 with none, or a real address such as a data cell
```

<!-- spec:end -->

### 4.9 Method-Call Syntax

`x.f(a, b)` calls the function `f` with `x` as its first argument, when `x` has no member named `f`. Any function can be called this way; there are no methods to declare. (Elsewhere this is called uniform function call syntax.)

<!-- spec:begin compile -->

```ents
type Point = (x: f64, y: f64)

func length(p: Point) -> f64 => sqrt(p.x * p.x + p.y * p.y)
func scale(p: Point, factor: f64) -> Point => Point(p.x * factor, p.y * factor)
func double(n: u32) -> u32 => n * 2

export func a(p: Point) -> f64 => p.scale(2.0).length()      // length(scale(p, 2.0))
export func b(n: u32) -> u32 => n.double().double()          // any type has them, not only structs
export func c(xs: []u8) -> u32 => xs.len.double()            // .len is the slice's own member

test "method calls" {
  assert a(Point(3.0, 4.0)) == 10.0
  assert b(21) == 84
  assert c("abc") == 6
  assert (4:u32).double() == 8
}
```

1. **Members win.** If the type of `x` has a field `f`, directly or through one pointer, `x.f` is that field, whether or not it is called. What a slice, an array and a pointer have built in (`.ptr`, `.len`, `.*`, `.0`, the type views such as `.u32`) are members in this sense. A many-pointer has no `.len`, so `s.len()` for `s: [*]u8` calls a function `len`. Through two pointers there is no field: with `pp: **Point`, `pp.x` is `no field 'x' on type **Point`; write `pp.*.x`.
2. **The receiver is the first argument.** `x.f(a, b)` is `f(x, a, b)`. For a generic `f` ([8. Generics](#8-generics)), the receiver is the argument of the first parameter that is not comptime (a comptime function parameter counts as comptime), and the arguments written after it fill the other parameters in the order they are declared, comptime function parameters among them, wherever they stand: a comptime function parameter is skipped when the receiver is chosen, but its argument is written in both forms. Leaving out the type and value parameters is the inferred form, so the receiver usually decides the type parameters: with `func twice(comptime T: type, comptime f: (T) -> T, x: T)`, `(5:u16).twice(inc)` is `twice(inc, 5:u16)`, and with `func apply(comptime T: type, x: T, comptime f: (T) -> T)`, `(3:u32).apply(inc)` is `apply(3:u32, inc)` (explicitly, `(3:u32).apply(u32, inc)`). Writing them, each in its own place, is the explicit form: `v.push(u32, 7)` is `push(u32, v, 7)`, and with `func scale(x: T, comptime T: type, k: T)`, `(3:u64).scale(u64, 5)` is `scale(3:u64, u64, 5)`. A wrong count is given after the receiver: `'scale' expects 1 argument after the receiver, or 2 with its type argument written; got 3`.
3. **The receiver is passed as written.** It gets the conversions any argument gets (`*mut` to `*`, an array pointer to a slice, a narrower number widened) and nothing more: no address is taken of it, and no pointer is followed for it. With `p: *Point`, `p.norm2()` for `norm2(p: Point)` is `receiver: cannot assign *Point to Point`: write `p.*.norm2()`.
4. **Calls chain left to right.** `v.last().double()` is `double(last(v))`.
5. **It is only syntax.** `x.f(a)` and `f(x, a)` are the same call and compile to the same code. `f` is the one function of its name ([One Function per Name](#one-function-per-name)). A builtin is called the same way: `x.sqrt()`, `a.min(b)`. So is a nested function seen there (`w.double()`, [Nested Functions](#nested-functions)), and a comptime function parameter's argument can be written in this form too (`xs.sort(closer)`). A parameter or loop variable that has a function's name hides the function in this form too: with a parameter `double: u32`, `double.double()` is `double(double)`, a call of a `u32`, and is refused: `no field 'double' on type u32, and 'double' here is the parameter double: u32, which is no function`. A variable with a builtin's name hides nothing ([10](#10-builtin-functions)), so with a parameter `max: u32`, `max.max(4)` is `max(max, 4)`, the builtin.

6. **A receiver is any argument, a type's name too.** An enum has no members, so `c.light()` and `Red.light()` are `light(c)` and `light(Red)` ([2.9](#29-enum-types-algebraic-data-types)). A type's name is a receiver as it is an argument: with `func size(comptime T: type) -> u32 => sizeof(T)`, `Point.size()` is `size(Point)`, as `u32.size()` is `size(u32)`. Where the first parameter takes a value, a type's name there is the error it is as any argument: `Point.length()` for `length(p: Point)` is `'Point' is a type; a type can only be passed for a comptime parameter`, and `Color.light()` is `'Color' is an enum: a value of it is one of its variants (Red or Grey)`.

```ents
enum Color { Red, Grey(b: u8) }
type Point = (x: f32, y: f32)

func size(comptime T: type) -> u32 => sizeof(T)
func light(c: Color) -> u8 => if let Red = c { 255 } elif let Grey(b) = c { b }

test "a variant and a type's name are receivers" {
  assert Red.light() == 255 && Grey(7).light() == 7
  assert Point.size() == 8 && Color.size() == 2 && u32.size() == 4
}
```

```ents
enum Color { Red, Grey(b: u8) }
type Point = (x: f32, y: f32)

func light(c: Color) -> u8 => 0
func length(p: Point) -> f32 => p.x

func a() -> f32 => Point.length()
func b() -> u8 => Color.light()
```

```errors
'Point' is a type; a type can only be passed for a comptime parameter
'Color' is an enum: a value of it is one of its variants (Red or Grey)
```


```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func last(comptime T: type, v: *Vec(T)) -> T {
  assert v.len > 0
  return v.ptr[v.len - 1]
}
func push(comptime T: type, v: *mut Vec(T), x: T) {
  assert v.len < v.cap
  v.ptr[v.len] = x
  v.len += 1
}
func double(n: u32) -> u32 => n * 2

export func f(v: *mut Vec(u32), x: f64) -> u32 {
  v.push(7)                                        // push(v, 7): T = u32, from v
  v.push(u32, 8)                                   // push(u32, v, 8)
  return v.last().double() + (x.sqrt().min(9.5) to u32)
}
```

is the same module as the one written with plain calls:

```ents same-wasm
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func last(comptime T: type, v: *Vec(T)) -> T {
  assert v.len > 0
  return v.ptr[v.len - 1]
}
func push(comptime T: type, v: *mut Vec(T), x: T) {
  assert v.len < v.cap
  v.ptr[v.len] = x
  v.len += 1
}
func double(n: u32) -> u32 => n * 2

export func f(v: *mut Vec(u32), x: f64) -> u32 {
  push(v, 7)
  push(u32, v, 8)
  return double(last(v)) + (min(sqrt(x), 9.5) to u32)
}
```

A value is held in registers and has no address, so a function that takes a pointer cannot be called on one. This is why a container's header lives in memory ([8.5](#85-generic-types)):

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func push(comptime T: type, v: *mut Vec(T), x: T) {
  assert v.len < v.cap
  v.ptr[v.len] = x
  v.len += 1
}

func f(v: Vec(u32)) { v.push(7) }
```

```errors
push takes *mut Vec(u32) first; the receiver is a Vec(u32), which is held in registers and has no address
```

An array written out is not such a value: passed for a pointer it is laid out in memory, as it is when it is the first argument, so `[1, 2, 3].sum()` calls `sum(r: *[3]i32)`, and `[[x, 2], [3, 4]].f()` calls `f(m: *[2][2]i32)` with `x` stored into its first row.

Otherwise the errors of `x.f(a)` are those of `f(x, a)`, reported at the name of the method and worded for the call as it was written: `x` is the receiver and the arguments are counted after it, as in `'double' expected 0 arguments after the receiver, got 1` for `n.double(1)`. With neither a member nor a function of that name, one error says both. A field that is called is still the field:

```ents
type Box = (size: u32, n: u32)
func size(b: Box) -> u32 => b.size * b.n

func f(b: Box) -> u32 => b.area(2)
func g(b: Box) -> u32 => b.size()
```

```errors
no field 'area' on type Box, and no function 'area' accepts (Box, int(2))
cannot call non-function type: u32 ('size' is a field here, and a field wins over the function 'size': write size(...))
```

A type written on a literal binds more loosely than a member does, so a literal that is given its type is a receiver in parentheses: `(4:u32).double()`. An untyped number needs none: `7.double()` is `double(7)`, since a point followed by a name never makes a float ([Float Literals](#float-literals)), and `2.25.sqrt()` is `sqrt(2.25)`.

```ents
func double(n: u32) -> u32 => n * 2
func larger(max: u32) -> u32 => max.max(4)       // max(max, 4), the builtin
func twice(double: u32) -> u32 => double.double()
```

```errors
no field 'double' on type u32, and 'double' here is the parameter double: u32, which is no function
```

<!-- spec:end -->

---

## 5. Statements & Control Flow

A block, `{ ... }`, is a sequence of statements, run in order. Statements need no separator ([1.6](#16-statements-and-line-breaks)). The statements are:

| Statement | What it does | Section |
|---|---|---|
| `let` | declares variables | [3.3](#33-variables) |
| `x = v`, `x += v`, `(a, b) = v`, … | assigns: one place, or several variables through a pattern | [4.5](#45-assignment-and-compound-assignment) |
| an expression | is evaluated and its value dropped: a call, an `if` | [5.1](#51-conditionals) |
| `while`, `for`, `loop` | repeats a body | [5.2](#52-loops) |
| `return`, `break`, `continue` | leaves the function, the loop, or the pass of the loop | [5.3](#53-control-statements) |
| `defer` | runs a call when its block exits | [Defer](#defer) |
| `assert` | traps when a condition is false | [Assertions](#assertions) |
| `func` | declares a nested function, which reads and assigns the variables of the function around it | [3.4](#nested-functions) |

`if` is an expression. Written as a statement, it runs for what its branches do; written where a value is wanted, it gives one. There is no `match` or `switch`: an `if` chain compares, and `if let` and `elif let` take an enum apart ([Variant Patterns](#variant-patterns)).

**Bodies.** A function's body is a block, or `=>` and one expression ([3.4](#34-functions)). Each branch of an `if`, and `while`, `for` and `loop`, take a block. An arrow body is one expression, never a statement: `func f() => t = 6` is a syntax error, since an assignment is a statement. A block is always the body of something: a `{ ... }` standing alone among statements is a syntax error, so a `defer` runs at the end of a function body, a branch or a loop body, never of a block of its own. A value that nothing takes is dropped: `for x in xs { h.push(x) }`, with a `push` that returns a `bool`, calls `push` on each pass and drops what it gives.

<!-- spec:begin compile -->

```ents
global ticks: u32 = 0

func tick() { ticks += 1 }

func sign(x: i32) -> i32 => if x < 0 { -1 } elif x > 0 { 1 } else { 0 }

func run(n: u32) {
  for _ in n { tick() }
  while ticks < 10 { tick() }
}

func counted() -> u32 {
  ticks += 1
  return ticks
}

func dropped(xs: []u32) {
  for _ in xs { counted() }             // its u32 is dropped
  if xs.len > 2 { counted() } else { counted() }
}

test "a value nothing takes is dropped" {
  assert sign(-4) == -1
  assert sign(0) == 0
  run(3)
  assert ticks == 10
  dropped(&[1, 2, 3])
  assert ticks == 14
}
```

```ents
func pick(k: u32) -> (value: u32) {
  value = 0
  {
    value = 6
  }
}
```

```errors
Line 3, col 3
```

<!-- spec:end -->

### 5.1 Conditionals

`if condition body` is followed by any number of `elif condition body` and at most one `else body`. The conditions are evaluated in order, and the body of the first one that holds runs; the conditions after it are not evaluated. When none holds, the `else` body runs, if there is one. In place of a condition, an `if` or an `elif` can take `let name = value`, which holds where the value has one, with `name` bound to it in that body ([`if let` Bindings](#if-let-bindings)). The keyword is `elif`: `else if` is a syntax error, since `else` takes a block. An `if` compiles to a wasm `if`, and each `elif` to an `if` in the `else` of the one before.

<!-- spec:begin compile -->

```ents
global warnings: u32 = 0
global failures: u32 = 0

func report(level: u32) {
  if level >= 2 {
    failures += 1
  } elif level == 1 {
    warnings += 1
  }
}

test "the first condition that holds picks the branch" {
  report(1)
  report(3)
  report(0)
  assert warnings == 1
  assert failures == 1
}
```

```ents
func pick(a: bool, b: bool) -> i32 => if a { 1 } else if b { 2 } else { 3 }
```

```errors
Line 1, col 55
```

<!-- spec:end -->

A condition is a `bool`. A number, a pointer or an optional is not true or false by itself: compare a number (`if n != 0`), and resolve an optional with `if let` ([6.3](#63-if-let-bindings)) or `??`. The same goes for the conditions of `while`, `when` and `assert`, and for the operands of `&&`, `||` and `!`.

<!-- spec:begin compile -->

```ents
func f(n: u32) -> u32 {
  if n {
    return 1
  }
  return 0
}
```

```errors
condition must be bool, not u32
```

<!-- spec:end -->

**As a value.** An `if` with an `else` gives the last expression of the branch taken. Its completing branches agree by [3.3](#33-variables), including every `elif` and `elif let`. Branches that exit contribute no value.

With `x: u8`, `if p { x } else { 1 }` is a `u8` and `if p { x } else { 300 }` is an error. With only literals the type is their union, so `if p { 1 } else { 300 }` can be a `u16` or default to `i32`.

<!-- spec:begin compile -->

```ents
func clamp(x: i32, lo: i32, hi: i32) -> i32 => if x < lo { lo } elif x > hi { hi } else { x }

func widest(small: bool, n: u8, big: u64) -> u64 {
  let v = if small { n } else { big }    // a u64: n widens to it
  return v
}

func signed(c: bool, a: u8, b: i8) -> i16 {
  let v = if c { a as i16 } else { b }
  return v
}

func or_minus(c: bool, n: u32) -> i64 {
  let v = if c { n as i64 } else { -1 }
  return v
}

func nested(a: bool, b: bool, xs: []i32) -> u32 {
  let v = if a { xs } else { if b { &[1] } else { &[] } }
  return v.len
}

func values(c: bool, xs: []i32) -> []i32 => if c { xs } else { &[7, 8] }

func pick(c: bool) -> i32 {
  let v: i32 = if c { 200:u16 } else { 300 }
  return v
}

func bit(c: bool) -> u32 => if c { 1 } else { 0 }   // a constant: a u32 holds 1 and 0

// The number the leading digits of s spell.
func leading(s: []u8) -> (number: u32) {
  number = 0
  for c in s {
    let d = if c >= '0' && c <= '9' { c - '0' } else { break }   // a branch that exits has no value
    number = number * 10 + d
  }
}

test "an if with an else is a value" {
  assert clamp(15, 0, 10) == 10
  assert clamp(-3, 0, 10) == 0
  assert widest(true, 200, 9) == 200
  assert signed(true, 200, -1) == 200 && signed(false, 200, -1) == -1
  assert or_minus(true, 4000000000) == 4000000000 && or_minus(false, 0) == -1
  assert nested(false, true, &[1, 2]) == 1
  assert nested(false, false, &[1, 2]) == 0
  assert values(false, &[1]).len == 2
  assert pick(true) == 200 && pick(false) == 300
  assert bit(true) == 1 && bit(false) == 0
  assert leading("42x7") == 42
}
```

```ents
func f(c: bool) -> i32 {
  let x = if c { 1 }
  return x
}

func g(c: bool, t: i32) -> i32 => if c { t } else { t = 0 }

func byte(c: bool) -> u8 => if c { 200:u8 } else { 300 }

func bit(c: bool) -> u8 => if c { 1 } else { 300 }
```

```errors
cannot assign () to i32
cannot assign () to i32
cannot assign int(300) to u8
cannot assign int(1|300) to u8
```

<!-- spec:end -->

Used as a statement, an `if` has no value to agree on: its branches can end in anything, and a value one of them leaves is dropped. A `let` in a branch is seen to the end of that branch ([3.3](#33-variables)), as the binding of an `if let` or `elif let` is.

### 5.2 Loops

| Loop | Runs its body |
|---|---|
| `while condition body` | as long as the condition holds, tested before each pass |
| `while let pattern = value body` | as long as the value matches, computed and tested before each pass ([`while let`](#while-let)) |
| `for x in iterable body` | once for each number of a count, or for each element of an array or slice |
| `loop body` | until a `break` or a `return` leaves it |

A `loop` may have a name, a label, `loop name body`, which a `break` or `continue` names to go to it from inside another loop ([`do` and Labels](#do-and-labels)); a `while` or `for` has none. `do body`, which runs its body once and is left by `break`, is no loop ([`do` and Labels](#do-and-labels)).

`break` leaves the innermost loop (or a `do` inside it), and `continue` ends the pass: a `while` tests its condition again, a `for` goes on to its next number or element, and a `loop` runs its body again ([5.3](#53-control-statements)). A loop is a statement and has no value. Each compiles to a wasm `loop` inside a `block`, or for a count loop inside an `if` on the count (and a `for` over a `*[0]T` to no loop at all): the end of a pass branches back to the `loop`, and `break` branches out of the `block` or the `if`. A `while` tests its condition at the top of each pass. A count loop tests its count once, before its first pass, and then whether to go on after each pass; so does a slice walk, which tests its length once and then whether elements are left; and a walk over a `*[N]T` with `N` above 0, which always has a first pass, is tested only after each pass. [11.3](#113-control-flow-instructions) gives each instruction by instruction. A `loop` that no `break` leaves ends only by `return` (or a trap), so a function body that ends in one returns on every path ([3.4](#34-functions)).

<!-- spec:begin compile -->

```ents
func gcd(a: u32, b: u32) -> u32 {
  while b != 0 {
    (a, b) = (b, a % b)
  }
  return a
}

// The number of decimal digits of n.
func digits(n: u32) -> u32 {
  let count: u32 = 0
  loop {
    count += 1
    n /= 10
    return count when n == 0
  }
}

test "while and loop" {
  assert gcd(48, 18) == 6
  assert digits(0) == 1
  assert digits(4096) == 4
}
```

<!-- spec:end -->

#### `while let`

`while let p = value { … }` runs its body as long as an `if let p = value` would run its branch, with the same names bound: an optional that is not none, an index or a range that is in range, or a variant of an enum ([5.1](#51-conditionals)). The value is computed again before each pass, one after a `continue` too. It is exactly `loop { if let p = value { … } else { break } }`, compiles to the same wasm, and needs no rule of its own: a `break` leaves it, a `continue` goes to the next test, and a name is seen in the body alone. It has no `elif` and no `else`.

Like a `while` it may run no pass, so what the body alone assigns may be unassigned after it. A plain pointer is never none, so a `while let` over one is left only by a `break` or a `return`.

<!-- spec:begin compile -->

```ents
type Node = (next: ?*Node, value: u32)

func sum(at: ?*Node) -> (total: u32) {
  total = 0
  while let node = at {
    total += node.value
    at = node.next
  }
}

enum Token { Number(value: u32) Skip End }

data text = "12 7"

// The token at p, of one digit.
func token(p: u32) -> Token {
  let c = text[p] ?? 0
  return if c == 0 { End } elif c == ' ' { Skip } else { Number(c - '0') }
}

// The digits before the first space, added up.
func first_word() -> (total: u32) {
  let p: u32 = 0
  total = 0
  while let Number(value) = token(p) {
    total += value
    p += 1
  }
}

// Where x is in xs, or xs.len.
func find(xs: []u8, x: u8) -> (i: u32) {
  i = 0
  while let y = xs[i] {
    break when y == x
    i += 1
  }
}

test "while let" {
  let last: *Node = &(none, 3)
  let first: *Node = &(last, 4)
  assert sum(first) == 7
  assert sum(none) == 0
  assert first_word() == 3
  assert find("lantern", 't') == 3
  assert find("lantern", 'z') == 7
}
```

```ents
func f(n: u32) {
  while let x = n { }
}
```

```errors
while let requires an optional expression or bounds-checked index
```

<!-- spec:end -->

A `for` binds one variable, `for x in xs`, or two, `for i, x in xs`: the index first, then the element. Each is a plain name. A pattern is not a binding (`for (a, b) in pairs` is a syntax error): take an element apart with a `let` in the body ([3.3](#33-variables)). A loop that doesn't use its variable writes `_` in its place, which binds nothing: `for _ in n` ([6.4](#64-let-destructuring)).

#### Counting

`for i in n` runs its body `n` times, with `i` counting from 0 up to `n - 1`. The count is an integer of at most 32 bits (`a loop count must be an integer of at most 32 bits, not i64`, or `... not f64` for a float), evaluated once, before the loop: changing what it was computed from inside the loop doesn't change how often it runs. `i` is a `u32` that starts at 0, and the body cannot assign it ([Loop Variables](#loop-variables)). Before the first pass the loop tests whether the count is above 0, signed for a signed count (a constant count needs no test: [11.3](#113-control-flow-instructions)), so a negative count runs the loop zero times, and a count that isn't negative is the same number as a `u32`. After each pass, one a `continue` ends too, `i` is stepped by 1, and the next pass runs while `i` is below the count, the two compared as `u32`s for either kind of count ([11.3](#113-control-flow-instructions)). With a constant count `N` (a number, a `def`, a value parameter, `p.len` or `sizeof(T)`), `i` is a `u32#N` ([Ranged Integers](#ranged-integers)), which proves an index into a `*[N]T` with no run-time check. A count that is a plain variable gives `i` no range. A ranged one gives `i` the range below the count's largest value, since the count is tested before each pass: with `n: u32#5`, `for i in n` makes `i` a `u32#4`, and `for i in k & 7` (a `u32#8`) a `u32#7`; a count of `u32#1`, whose largest value is 0, runs no pass and leaves `i` a plain `u32`. A literal count defaults to `i32`, so a larger count needs a type, as in `for i in 3000000000:u32`. A negative count runs no passes. With `def n = 8`, `for k in n / 4` gives `k` the range `u32#2`.

There is no range form: `for i in 2..10` is a syntax error. Count from 0 and add the start, or loop over the elements of a range of an array or slice ([4.8](#48-slicerange-syntax)). A count loop has one variable: `for i, j in n` is `a count loop has one variable: for j in n counts, and an index is for an element loop over an array or slice`.

<!-- spec:begin compile -->

```ents
data weights = [1:u32, 10, 100]
data counts = [4:u32, 2, 7]

func total() -> (sum: u32) {
  sum = 0
  for i in weights.len {
    sum += weights[i] * counts[i]  // i is a u32#3: neither index needs a check
  }
}

// The sum of the numbers from lo up to hi, hi left out.
func span(lo: i32, hi: i32) -> (sum: i32) {
  sum = 0
  for k in hi - lo {               // a negative count runs no pass
    sum += lo + k as i32
  }
}

func passes(n: u32) -> (count: u32) {
  count = 0
  for _ in n {
    count += 1
  }
}

func signed_passes(n: i32) -> (count: u32) {
  count = 0
  for _ in n {
    count += 1
  }
}

func nothing() -> (count: u32) {
  count = 0
  for _ in -3 {
    count += 1
  }
}

// The weights of the first n kinds: n is at most 3, so i is a u32#3.
func first(n: u32#4) -> (sum: u32) {
  sum = 0
  for i in n {
    sum += weights[i]
  }
}

// A u32 count past the largest i32
func past() -> (count: u32) {
  count = 0
  for _ in 3000000000:u32 {
    count += 1
    break when count == 4
  }
}

test "counting" {
  assert total() == 724
  assert span(2, 5) == 9
  assert span(5, 2) == 0
  assert passes(0) == 0
  assert passes(1) == 1
  assert passes(3) == 3
  assert signed_passes(3) == 3
  assert signed_passes(-3) == 0
  assert nothing() == 0
  assert past() == 4
  assert first(2) == 11 && first(3) == 111
}
```

```ents
func pairs() -> (total: u32) {
  total = 0
  for i, j in 5 { total += j }
}
func skip() -> (count: u32) {
  count = 0
  for i in 10 {
    if i == 2 { i = 7 }
    count += 1
  }
}
```

```errors
a count loop has one variable
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
```

<!-- spec:end -->

#### Elements

`for x in xs` runs its body once for each element of `xs`, first to last, with `x` a copy of the element; `for i, x in xs` also gives the element's index `i`, a `u32` from 0. Over a `*[N]T` the index is a `u32#N`, as a loop's own variables are read-only ([Loop Variables](#loop-variables)), so it proves an index into another array of N elements: over `xs: *[3]u32`, `ys[i]` needs no check for `ys: *[3]u32`. Over a slice it is a plain `u32` that is below the slice's length, so `xs[i] = 0` in `for i, x in xs` needs no check ([Ranged Integers](#ranged-integers)). These have elements a loop walks:

- a slice, `[]T` or `[]mut T`;
- a pointer to a fixed array, `*[N]T` or `*mut [N]T`: a `data` block, a string literal, or a fixed array that lies in memory, such as the field `p.cells` of the struct a pointer `p` points to;
- a pointer to an array of arrays, `*[N][M]T`, whose elements are its rows, each a `[M]T` value loaded whole ([Nesting](#nesting)); to walk the elements of each row, take each row's address, `for &row in m { for x in row { ... } }` ([Element Addresses](#element-addresses)). An array of pointers to rows, `*[N]*[M]T` or `*[N]*[!]T`, is a pointer to a fixed array too, each element a row pointer.

The loop walks a pointer from the first element to the end of the array, loading each element into the variable as it gets there, so it needs no bounds checks. It runs one pass for each element, `N` for a `*[N]T` and `len` for a slice, from whatever address it starts at: a `*[N]T` walk stops when the pointer reaches the address `N` elements past its start, and a slice walk counts the elements it has left ([11.3](#113-control-flow-instructions)). With an index, `for i, x`, the index is what counts the passes, as in `for i in N` or `for i in xs.len`, and each element is read at the first one's address plus `i` times its size, the same address the pointer would be at: the loop is the index loop written by hand, and keeps no pointer. A loop over a range `s[a..b]` whose start isn't 0 is the loop over its bounds: what counts the passes goes from `a` to `b`, each element is read from `s` at it, and the index `i` is how far it is from `a`, so `a + i` is the count itself. So is one over `s[a..b] ?? []`, which has no pass where the range doesn't fit, with one test of `a < b && b <= s.len` before it, or is the loop over `s[a..b]` alone where the range is proven, as the `??` is then never used; one over `s[1..] ?? s`, as an `s` that has no second part has no elements; and one over a variable that a `let` or an `if let` gives such a range, where only loops read the variable. A slice or array pointer is not checked against memory, so one that reaches past the end of memory, made from a number (`(0xFFFFFFF0:u32 as [*]u8, 32)`, `4096 as *[1073741823]u32`) or with a length too large for its address, traps at the first element past the end, as a load there does ([9.7](#97-traps)), after the passes over the elements before it. A loop whose element is `_` loads nothing, so it runs its passes without that trap. (In a memory of 65536 pages, the whole 4 GiB, every 32-bit address is in it: the pointer goes on from the last address to 0 instead, and only an element that straddles 2^32 traps. So does the walk of a `*[!]T` with no terminator.) The slice or pointer is evaluated once, before the loop: assigning another slice to the variable it came from changes nothing about the loop. The elements are read one pass at a time, so a write to a later element in the body is what the loop reads when it gets there. An element can be of any type: a struct or a slice is loaded whole, each of its values into a register. The variable is a copy, and read-only: to change it, copy it into a `let`.

<!-- spec:begin compile -->

```ents
type Spot = (c: i32, di: i32, room: i32)

data grid: *[2][3]u8 = [[1, 2, 3], [4, 5, 6]]

func total(list: []Spot) -> (sum: i32) {
  sum = 0
  for s in list {
    sum += s.c + s.di + s.room
  }
}

// The index of the first c in s, or s.len.
func find(s: []u8, c: u8) -> u32 {
  for i, x in s {
    return i when x == c
  }
  return s.len
}

// How many times the values rise from one element to the next.
func rises(xs: []i32) -> (count: u32) {
  count = 0
  let prev = xs[0] ?? 0
  for x in xs[1..] ?? xs {
    if x > prev {
      count += 1
    }
    prev = x
  }
}

func grid_sum() -> (sum: u32) {
  sum = 0
  for &row in grid {               // the address of each row, a *[3]u8
    for x in row {
      sum += x
    }
  }
}

data names: *[3]*[!]u8 = ["ada", "grace", "alan"]

func name_len() -> (len: u32) {
  len = 0
  for name in names {              // each element is a *[!]u8
    len += cstr_len(name)
  }
}

data weights = [1:u32, 10, 100]

func dot(xs: *[3]u32) -> (sum: u32) {
  sum = 0
  for i, x in xs {
    sum += x * weights[i]          // i is a u32#3: no check
  }
}

// The index in xs of the first x from a place on: a loop over a range of xs,
// with one test, from < xs.len, before it.
func index_from(xs: []i32, x: i32, from: u32) -> i32 {
  if let rest = xs[from..] {
    for i, y in rest {
      return (from + i) as i32 when y == x
    }
  }
  return -1
}

// No pass where lo..hi doesn't fit; the bounds are read once, before the loop.
func span_sum(xs: []i32, lo: u32, hi: u32) -> (sum: i32) {
  sum = 0
  for i, x in xs[lo..hi] ?? [] {
    lo = 0
    sum += x * 10 + i as i32
  }
}

data nothing: *[0]u32 = []

func empty() -> (count: u32) {
  count = 0
  for x in nothing {               // a *[0]u32 runs no pass
    count += 1
  }
}

test "element loops" {
  assert empty() == 0
  assert dot(&[3, 2, 1]) == 123
  assert total(&[Spot(1, 2, 3), Spot(4, 5, 6)]) == 21
  assert find("hello", 'l') == 2
  assert find("hello", 'z') == 5
  assert rises(&[1, 3, 2, 5]) == 2
  assert rises(&[]) == 0
  assert index_from(&[7, 8, 7], 7, 1) == 2 && index_from(&[7, 8, 7], 8, 2) == -1
  assert index_from(&[7], 7, 1) == -1 && index_from(&[7], 7, 2) == -1
  assert span_sum(&[1, 2, 3, 4], 1, 3) == 51
  assert span_sum(&[1, 2], 1, 1) == 0 && span_sum(&[1, 2], 1, 3) == 0
  assert grid_sum() == 21
  assert name_len() == 12
}
```

<!-- spec:end -->

A terminated `*[!]T` is looped over up to its first zero element, each tested before its pass ([2.5](#25-pointer-types)). An element is loaded once: the value that is tested is the one the variable gets.

Nothing else is looped over, and each has its way:

- a many-pointer, `[*]T`, has no length: make a slice of it and a length, `let s: []T = (p, n)`;
- an array held in registers, a `[N]T` variable or an array literal written in place, is indexed by constants only ([2.4](#24-fixed-arrays-value-type)): a loop needs it in memory, so write `for x in &[1, 2, 3]` (a cell of its own, [Literals in Memory](#literals-in-memory)), give the variable a slice type, `let xs: []i32 = [1, 2, 3]`, or lay the array out with `data`;
- an optional slice, `?[]T`, may be none: resolve it with `if let` or `??` first;
- a pointer to one value, `*T`, and a number that isn't an integer of at most 32 bits.

<!-- spec:begin compile -->

```ents
func a(p: [*]u32) { for x in p { } }
func d(v: [3]u32) { for x in v { } }
func e(o: ?[]u32) { for x in o { } }
func f(n: i64) { for i in n { } }
```

```errors
cannot iterate over [*]u32: use a count, a slice, or a pointer to a fixed-size array
cannot iterate over [3]u32: use a count, a slice, or a pointer to a fixed-size array
cannot iterate over ?[]u32: it may be none — resolve it with 'if let' or '??' first
a loop count must be an integer of at most 32 bits, not i64
```

```ents
data name = "abc":*[!]u8
data grid: *[2][3]i32 = [[1, 2, 3], [4, 5, 6]]

func bytes(z: *[!]u8) -> (sum: u32) {
  sum = 0
  for c in z {                     // up to its zero
    sum += c
  }
}

func cells() -> (sum: i32) {
  sum = 0
  for &row in grid {               // the address of each row, a *[3]i32
    for x in row {
      sum += x
    }
  }
}

data samples = [1:u32, 2, 3]
data weights = [3:u32, 2, 1]

func dot() -> (sum: u32) {
  sum = 0
  for i in samples.len {           // i is a u32#3: it indexes both
    sum += samples[i] * weights[i]
  }
}

func literal() -> (sum: i32) {
  sum = 0
  for x in &[1, 2, 3] {            // & lays the literal out
    sum += x
  }
}

func first_column(p: *mut [2][3]i32) {
  for i in p.len {
    p[i][0] = 0                    // a write in place
  }
}

data board: *mut [2][3]i32 = mut [[1, 2, 3], [4, 5, 6]]

test "a terminated array, rows by their addresses, a count for two arrays" {
  assert bytes(name) == 294
  assert cells() == 21
  assert dot() == 10
  assert literal() == 6
  first_column(board)
  assert board[0][0] == 0 && board[1][0] == 0 && board[1][1] == 5
}
```

<!-- spec:end -->

#### Element Addresses

`for &x in xs` runs its body once for each element of a sequence in memory, as `for x in xs` does, with `x` the element's address instead of a copy: it is the loop form of `&xs[i]`, and compiles to the walk `for x in xs` makes, without the load. `for i, &x in xs` also gives the index; `&` goes on the element's name only, and a count loop (`for &i in 10`) has no elements to take the address of (`a count loop has no elements to take the address of: for i in n counts`). It walks every sequence `for x in xs` does, the same way: a `*[N]T`, a slice and the rows of a `*[N][M]T`; over a `*[!]T` it gives the addresses up to the zero, testing each element before its pass. An array held in registers has no addresses (`for &x takes the address of each element: [3]u32 is held in registers, which have no addresses`), and an optional sequence is resolved first, as for any loop.

The address is a pointer to the element, whatever its type, as writable as the sequence: `*T` over a `*[N]T`, a `[]T` or a `*[!]T` (which is always read-only), and `*mut T` over a `*mut [N]T` or a `[]mut T`. Over a `[]?*T` it is a `*?*T`: the slot is there, and the pointer in it may be none. Both names are read-only, as a loop's variables are; take a struct apart in the body, `let (a, b) = p.*`. A range is walked where it is proven, `for &x in xs[1..3]` over a `*[4]T`; otherwise resolve it first, `if let s = xs[a..b] { for &x in s { ... } }`.

<!-- spec:begin compile -->

```ents
type Particle = (x: i32, vx: i32)

data particles: *mut [3]Particle = mut [(1, 10), (2, 20), (3, 30)]
data grid: *[2][3]i32 = [[1, 2, 3], [4, 5, 6]]
data buf = mut [1:u8, 2, 3]

func step() {
  for &p in particles {            // a *mut Particle
    p.x += p.vx
  }
}

func weighted() -> (sum: i32) {
  sum = 0
  for i, &p in particles {
    sum += p.x * (i as i32 + 1)
  }
}

func cells() -> (sum: i32) {
  sum = 0
  for &row in grid {               // a *[3]i32
    for x in row {
      sum += x
    }
  }
}

func clear(s: []mut u8) {
  for &b in s {
    b.* = 0
  }
}

test "element addresses" {
  step()
  assert particles[2].x == 33
  assert weighted() == 11 + 22 * 2 + 33 * 3
  assert cells() == 21
  clear(buf)
  assert buf[2] == 0
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
func a(n: u32) { for &i in n { } }
func b(v: [3]u32) { for &x in v { } }
func c(s: []u8) { for &x in s { x.* = 1 } }
```

```errors
a count loop has no elements to take the address of: for i in n counts
for &x takes the address of each element: [3]u32 is held in registers, which have no addresses
cannot write through const pointer — use *mut for mutable access
```

<!-- spec:end -->

#### Loop Variables

<!-- spec:begin compile -->

The variables of a loop, its element and its index, are seen in its body only. They cannot have the name of a variable seen where the loop is: a parameter, a `let` before the loop ([3.3](#33-variables)), the variable of a loop or `if let` the loop is in, or a global. Nor can they have the name of a `def` or a `data` block, which stand for a value wherever they are written, nor of a nested function of the function the loop is in, declared before or after the loop (`'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it`, [Nested Functions](#nested-functions)). So a loop never hides a variable, and never changes one:

```ents
func count(n: u32) -> u32 {
  let t: u32 = 0
  for n in n {
    t += 1
  }
  return t
}

func after() -> u32 {
  let c: u32 = 5
  for c in 3 {
  }
  return c
}

func grid() -> u32 {
  let t: u32 = 0
  for i in 3 {
    for i in 4 {
      t += 1
    }
  }
  return t
}

global total: u32 = 0
data bytes = [1:u8, 2, 3]
data cells = [1:u32, 2, 3]

func sum3() {
  for total in 3 {
  }
}

func walk() -> u32 {
  let t: u32 = 0
  for bytes in bytes {
    t += bytes
  }
  return t
}

func pick(i: u32) -> u32 {
  if let v = cells[i] {
    for v in 3 {
    }
    return v
  }
  return 0
}

func res() -> (t: u32) {
  for t in 3 { }
  return 0
}
```

```errors
'n' is already declared: a loop variable cannot reuse the name of a parameter (first declared at 1:12)
'c' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 10:7)
'i' is already declared: a loop variable cannot reuse the name of a loop variable in scope (first declared at 18:7)
'total' is already declared: a loop variable cannot reuse the name of a global (first declared at 26:8)
'bytes' is already declared: a loop variable cannot reuse the name of a data block (first declared at 27:6)
'v' is already declared: a loop variable cannot reuse the name of an if let binding in scope (first declared at 44:10)
't' is already declared: a loop variable cannot reuse the name of a variable in scope
```

After the loop its names are free again. A later loop can use them, for elements of another type, and a `let` after the loop declares a variable of its own. A function of the module has no value: a loop variable of its name hides it in the body.

```ents
data bytes = [1:u8, 2, 3]
data wides = [1.5, 2.5]

func scale() -> f64 => 2.0

func total() -> f64 {
  let s: f64 = 0.0
  for v in bytes {
    s += v to f64
  }
  for v in wides {
    s += v
  }
  for scale in 2 {
    s += scale to f64
  }
  let v: f64 = 0.5
  return s * scale() + v
}

test "a loop's variables are its body's" {
  assert total() == 22.5
}
```

<!-- spec:end -->

A loop's variables are read-only: its counter, its index and its element. Assigning one, with `=`, a compound assignment or a pattern, in the body or in a nested function the body declares, is `cannot assign to 'i': a loop variable is read-only: copy it into a let to change it` (`cannot assign to 'i': ...` in a pattern). Where a part of an element that lies in writable memory is assigned, `for e in pool.items { e.x = 1 }`, the error says how to change it there: `cannot assign to 'e': a loop variable is a copy of the element: to change it in memory, loop with for &e`. So a count's variable is the pass's number, an index is the element's position, and each is in its range ([Counting](#counting), [Elements](#elements)). A loop is steered with `break`, `continue` and `break when`; a value that changes is a `let`, before the loop or in its body, which may start as a copy of a loop variable:

<!-- spec:begin compile -->

```ents
func steer() -> (passes: u32) {
  passes = 0
  for i in 10 {
    passes += 1
    if i == 2 { i = 7 }
  }
}
func shift(xs: []u32) -> u32 {
  let last: u32 = 0
  for i, x in xs {
    i += 100
    last = i
  }
  return last
}
func zero(xs: []u32) -> (total: u32) {
  total = 0
  let y: u32 = 0
  for x in xs {
    (x, y) = (0, 1)
    total += x
  }
}
```

```errors
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
cannot assign to 'x': a loop variable is read-only: copy it into a let to change it
```

```ents
// Each index plus 100: a copy changes, the index does not.
func shifted(xs: []u32) -> (sum: u32) {
  sum = 0
  for i, x in xs {
    let k = i
    k += 100
    sum += k
  }
}

test "a copy of a loop variable is a variable" {
  assert shifted(&[7, 7, 7]) == 303
}
```

<!-- spec:end -->

### 5.3 Control Statements

#### `return`

`return value` ends the function with that value as its result, checked against the result type as a `let` of that type checks its value. A bare `return` gives back the named results, or ends a function that has no result. An unnamed result needs a value (`return needs a value: the function returns i32`). `return` takes the expression after it, on its line or the next ([1.6](#16-statements-and-line-breaks)), so a bare `return` is written last in its block or with its `when`: a bare `return` on its own line followed by `assert c` takes `assert` as its value, a name (`unknown identifier 'assert'`), as it takes any line that starts with a name. Before the function ends, `return` runs the deferred calls of every block it is in ([Defer](#defer)). Reaching the end of a block body acts like a bare return and reads the named results before the deferred calls run ([3.4](#34-functions)). In a nested function, `return` leaves the nested function only, and runs only its deferred calls ([Nested Functions](#nested-functions)).

#### `break` and `continue`

`break` leaves the innermost loop or `do` around it, whichever is nearer ([`do` and Labels](#do-and-labels)), and `continue` ends the pass of the innermost loop ([5.2](#52-loops)), passing over any `do` between, as a `do` has no head to go back to. So inside a loop, a `break` in a `do` leaves the `do`, not the loop, and a `continue` there goes on with the loop's next pass. The loop includes its `while` condition or `for` iterable. A `break` there skips the loop and a `continue` evaluates the condition or iterable again. Neither takes a value. Either may name what it goes to, from any depth, through the loops and dos between: `break name` leaves the `do` or `loop` of that name around it, which is how a `break` leaves several loops at once, and `continue name` goes to the head of the `loop` of that name. A `continue` never goes to a `do`, named or not: `continue name` that names a `do` is an error. An unnamed `continue` is written inside a loop, and an unnamed `break` inside a loop or a `do`: one outside them is `cannot break outside a loop or do` (`cannot continue outside a loop`), also after a loop has ended. Neither leaves a nested function, named or not: in one, they act on its own loops and dos, and one outside them is `cannot break out of a nested function` (`cannot continue out of a nested function`), even where the function around it is in a loop ([Nested Functions](#nested-functions)). Each runs the deferred calls of the blocks it leaves inside the loop or `do` it goes to.

<!-- spec:begin compile -->

```ents
data grid: *[3][3]u8 = [[1, 2, 0], [3, 0, 4], [0, 5, 6]]

// The sum of each row's cells before its first 0.
func leading() -> (sum: u32) {
  sum = 0
  for &row in grid {
    for c in row {
      break when c == 0            // leaves the loop over the cells
      sum += c
    }                              // and the loop over the rows goes on
  }
}

// The index of the first row of grid that holds x, or grid.len.
func row_of(x: u8) -> u32 {
  for i, &row in grid {
    for c in row {
      return i when c == x         // return leaves both loops
    }
  }
  return grid.len
}

test "break leaves the innermost loop" {
  assert leading() == 6
  assert row_of(4) == 1
  assert row_of(9) == 3
}
```

```ents
func skip(c: bool) -> u32 {
  for i in 3 { break when c }
  break when c
  return 1
}
func again() {
  continue
}
```

```errors
cannot break outside a loop or do
cannot continue outside a loop
```

<!-- spec:end -->

#### `do` and Labels

`do { … }` runs its body once, and a `break` in it leaves it: it is wasm's `block`. Written `do name { … }`, it has a name, a label, and `break name` (or `break name when c`) leaves it from anywhere inside it, through any loops and other dos between. A `loop` may have a label too, `loop name { … }`: `continue name` goes to its head and `break name` leaves it, from any depth. A `while` or a `for` has no label; the `continue` of an outer `for` is a `do` around its body, `for i in n { do next { … break next when c … } }`. Every structured shape of wasm's `block`, `loop`, `br` and `br_if` is written this way, each with the instructions it is in wasm.

A `do` is a statement and has no value. It has no head: `continue name` that names a `do` is `'name' is a do, which has no head to continue to: break name leaves it, and continue goes to the head of a loop`, and an unnamed `continue` goes past any `do` to the innermost loop. An unnamed `break` leaves the innermost `do` or loop, whichever is nearer, as wasm's `br 0` does: wrapping code in a `do` makes the `break`s in it that are not in an inner loop leave the `do` (the editor highlights the `do` or loop a `break` or `continue` goes to).

Labels are names of their own, apart from variables, functions and types: a label shadows nothing and nothing shadows it, so a `do` may have the name of a variable, and the label of a `break` or `continue` (below) is always a label, never the variable. Two of the dos and loops around a statement never have the same name: the inner one is `'name' already names a do or loop around this one: give this one another name`. One after another, neither inside the other, may. A label that no `do` or loop around a branch has, in its function, is `'name' names no do block or loop around this break`. A name after `break` or `continue` is its label only where it ends the statement: followed by `when`, the end of the line, a `}` or a comment. Any other name starts a statement of its own, so `break x = 1` is a `break` and then an assignment, `break f()` a `break` and then a call, and a name on the next line starts the next statement (unlike the value of a `return`, [return](#return)).

`do name { … }` compiles to `(block $name …)`, `break name` to `(br $name)` and `break name when c` to `(br_if $name c)`, with the deferred calls of the blocks it leaves before the `br` where there are any; an unnamed `do` is `(block $do …)`. A `loop name { … }` compiles as `loop { … }` does, with its labels named, `(block $name.break (loop $name … (br $name)))`: `continue name` is `(br $name)` and `break name` `(br $name.break)`. The compiler's own labels are keywords (`$break`, `$continue`, `$do`) or start with `__` (the `$__next` of a `for`), and no name does, so a label is always its name and none of them hides it. A `do` has no instruction but its `block`, and leaving it no flag and no call: in place of a flag that a loop sets and tests after it, or of a function that `return`s from the loop, a `do` and a `break name when c` are smaller ([11.3](#113-control-flow-instructions)).

<!-- spec:begin compile -->

```ents
data grid: *[3][3]u8 = [[1, 2, 0], [3, 0, 4], [0, 5, 6]]

// Whether some cell of grid is x: break found leaves both loops.
func holds(x: u8) -> bool {
  do found {
    for &row in grid {
      for c in row {
        break found when c == x
      }
    }
    return false
  }
  return true
}

// The first number from n up that no x of xs divides.
func coprime_from(n: u32, xs: []u32) -> u32 {
  loop trial {
    for x in xs {
      if n % x == 0 {
        n += 1
        continue trial             // the loop's head, from the for
      }
    }
    return n
  }
}

// x, or lo where x is below it; 0 stays 0.
func at_least(x: i32, lo: i32) -> i32 {
  do {
    break when x == 0
    return max(x, lo)
  }
  return 0
}

// The sum of xs, of which a 1 counts for nothing and anything above 9 for 9.
func capped_sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs {
    do {
      break when x > 9             // leaves the do
      continue when x == 1         // passes over the do: the next x
      total += x
      continue
    }
    total += 9
  }
}

test "break and continue go to the do or loop they name" {
  assert holds(5) && !holds(9)
  assert coprime_from(4, &[2, 3]) == 5
  assert coprime_from(8, &[2, 3]) == 11
  assert at_least(3, 5) == 5 && at_least(0, 5) == 0
  assert capped_sum(&[2, 1, 12, 3]) == 14
}
```

```wat
(func $at_least (param $x i32) (param $lo i32) (result i32)
  (block $do
    (br_if $do (i32.eq (local.get $x) (i32.const 0)))
    (select (local.get $x) (local.get $lo) (i32.gt_s (local.get $x) (local.get $lo)))
    (return))
  (i32.const 0))

(func $coprime_from (param $n i32) (param $xs_ptr i32) (param $xs_len i32) (result i32)
  (local $x i32)
  (local $__for_ptr_413 i32)
  (local $__for_left_413 i32)
  (block $trial.break
    (loop $trial
      (local.get $xs_ptr) (local.get $xs_len)
      (local.set $__for_left_413)
      (local.set $__for_ptr_413)
      (if $break (local.get $__for_left_413)
        (then
          (loop $__next
            (local.set $x (i32.load (local.get $__for_ptr_413)))
            (block $continue
              (if (i32.eq (i32.rem_u (local.get $n) (local.get $x)) (i32.const 0))
                (then
                  (local.set $n (i32.add (local.get $n) (i32.const 1)))
                  (br $trial))))      ;; continue trial
            (local.set $__for_ptr_413 (i32.add (local.get $__for_ptr_413) (i32.const 4)))
            (br_if $__next (local.tee $__for_left_413 (i32.sub (local.get $__for_left_413) (i32.const 1)))))))
      (local.get $n)
      (return)
      (br $trial)))
  (unreachable))
```

```ents
func once() -> (count: u32) {
  count = 0
  loop {
    count += 1
    break
    count += 10                  // a statement of its own, after the break
  }
}

test "a label is on its break's line" {
  assert once() == 1
}
```

```ents
func f(n: u32) -> u32 {
  do d {
    continue d
    break e
    do d { }
  }
  loop l {
    func g() { break l }
    continue
  }
}
func h() {
  do {
    continue
  }
}
```

```errors
'd' is a do, which has no head to continue to: break d leaves it, and continue goes to the head of a loop
'e' names no do block or loop around this break
'd' already names a do or loop around this one: give this one another name
cannot break out of a nested function
cannot continue outside a loop: a do has no head to continue to, and break leaves it
```

<!-- spec:end -->

#### `when`

`return`, `break` and `continue` take a `when condition` suffix: the statement happens only if the condition holds, and is `if condition { statement }` written shorter. The condition is evaluated first, and the value of a `return` only when the condition holds. A `break when` or `continue when` with no deferred calls to run compiles to one wasm `br_if`. Only these three take `when`: `defer f() when c` and `x = 1 when c` are syntax errors; write an `if` (for a deferred call, call a nested function that tests `c`).

<!-- spec:begin compile -->

```ents
global calls: u32 = 0

func cost() -> u32 {
  calls += 1
  return 7
}

func price(paid: bool) -> u32 {
  return cost() when paid        // cost() runs only when paid holds
  return 0
}

// The sum of the even numbers of xs, up to the first negative one.
func even_sum(xs: []i32) -> (sum: i32) {
  sum = 0
  for x in xs {
    break when x < 0
    continue when x % 2 != 0
    sum += x
  }
}

global seen: u32 = 0

func note(x: u32) {
  return when x == 0
  seen += x
}

test "when" {
  assert price(false) == 0
  assert calls == 0
  assert price(true) == 7
  assert calls == 1
  assert even_sum(&[2, 3, 4, -1, 6]) == 6
  note(0)
  note(5)
  assert seen == 5
}
```

<!-- spec:end -->

#### Defer

`defer f(x)` calls `f(x)` when the enclosing block exits, by any path: falling off its end, `break` or `continue` (which run the blocks they leave, up to the body of the loop or `do` they go to, that body included), or `return` (which runs every open block). Deferred calls run newest first, and only those reached before the exit run. The enclosing block is the innermost `{ ... }`: a function body, a branch, a loop body (so a `defer` there runs at the end of each pass) or a `do`'s body (where it runs when the `do` ends or is left). A body written with `=>` holds no statement, so no `defer`. A `defer` in a nested function belongs to it: it runs at that function's exits, never at those of the function around it, and the variables the nested function writes are given back after it has run ([Nested Functions](#nested-functions)).

`defer` takes a call, of a function or a method, and nothing else: `defer if dirty { flush() }`, `defer n + 1` and `defer inc` (a function's name, not called) are `defer takes a call: defer f(x)`, and a constructor, which is written as a call (`defer Pt(1, 2)`), is `defer takes a call of a function: Pt(...) makes a value, which nothing would take`; an assignment is a statement, so `defer x = 0` is a syntax error. A choice made at exit, or an assignment, is a function of its own: a nested function, which reads and writes the variables of its function, is the way to defer one ([Nested Functions](#nested-functions)).

<!-- spec:begin compile -->

```ents
global log: u32 = 0

func note(d: u32) { log = log * 10 + d }

func order() {
  defer note(1)
  defer note(2)
  note(3)
}

func late() {
  let d: u32 = 1
  defer note(d)
  d = 7
}

func early(stop: bool) -> u32 {
  defer note(1)
  return 5 when stop
  defer note(2)
  return 6
}

func passes() {
  for i in 3 {
    defer note(i)
    continue when i == 1
    note(5)
  }
}

func observed(k: u32) -> u32 {
  defer note(k)
  return k
}

test "deferred calls run at exit, newest first" {
  order()
  assert log == 321
  log = 0
  late()
  assert log == 7              // d as it is at exit
  log = 0
  assert early(true) == 5
  assert log == 1              // the second defer was not reached
  log = 0
  passes()
  assert log == 50152          // the end of each pass, continue included
  log = 9
  assert observed(5) == 5
  assert log == 95             // the defer noted k as 5
}
```

<!-- spec:end -->

- The deferred call, its arguments and its receiver too, is evaluated when the block exits, not when `defer` runs: `defer note(d)` notes `d` as it is at exit.
- `return e` evaluates `e` first, then runs the deferred calls, then returns the computed value. A deferred call can change a variable used in `e`. The caller still gets the value computed before the change.

<!-- spec:begin compile -->

```ents
global seen: u32 = 0

func pair(k: u32) -> (lo: u32, hi: u32) {
  func bump() {
    k += 1
    seen = k
  }
  defer bump()
  return (k, 20) when k > 4
  return (hi: 2, lo: k)
}

test "return computes the value before deferred calls run" {
  let a = pair(5)
  assert a.lo == 5 && a.hi == 20 && seen == 6
  let b = pair(1)
  assert b.lo == 1 && b.hi == 2 && seen == 2
}
```

```ents
func flush() { }

type Pt = (x: i32, y: i32)

func f(n: u32, dirty: bool) {
  defer if dirty { flush() }
  defer n + 1
  defer Pt(1, 2)
}
```

```errors
defer takes a call: defer f(x)
defer takes a call: defer f(x)
defer takes a call of a function: Pt(...) makes a value, which nothing would take
```

<!-- spec:end -->

- A deferred call's value is dropped. The function it calls returns as any does: a `return` in it leaves that function, and no `break` or `continue` crosses into it.
- A trap is not an exit of a block: it ends the whole call into wasm, and no deferred call runs ([9.7](#97-traps)).
- Deferred calls are emitted inline at each exit. There is no runtime cost and no extra wasm features.

Its main use is freeing what a block allocates, on every way out of it. With a bump allocator that is a mark taken on the way in and reset on the way out, as the library's `stack` module (`lib/stack.ents`) is used:

<!-- spec:begin compile -->

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> [*]mut u8 {
  assert n <= space.len - top      // not top + n <= space.len, which can wrap
  top += n
  return (space as [*]mut u8) + (top - n)
}

func reset(mark: u32) { top = mark }

// The sum of the squares below n, built in scratch memory.
func sum_squares(n: u32) -> (sum: u32) {
  let mark = top
  defer reset(mark)                // frees the scratch memory on every way out
  return 0 when n == 0             // runs reset(mark) first
  let squares = alloc(n * 4).u32
  for i in n {
    squares[i] = i * i
  }
  sum = 0
  for x in squares[..n] {
    sum += x
  }
}

test "defer frees on every way out" {
  assert sum_squares(4) == 14
  assert top == 0
  assert sum_squares(0) == 0
  assert top == 0
}
```

<!-- spec:end -->

#### Assertions

`assert condition` is a statement, in any function and in a test. The condition is a `bool` (`condition must be bool, not u32`). When it is false the program traps: `assert c` compiles to `(if (i32.eqz c) (then (unreachable)))`, one test and branch. Optimized builds keep it, as they keep every trap. It takes no message (`assert n > 0, "empty"` is a syntax error): a comment beside it says what it guards. In a test, a false `assert` also makes `encantis test` report its line.

<!-- spec:begin compile -->

```ents
// The mean of xs, rounded down; xs must not be empty.
func mean(xs: []u32) -> u32 {
  assert xs.len > 0
  let t: u64 = 0
  for x in xs {
    t += x
  }
  return (t / xs.len) to u32           // xs.len widens to the u64
}

test "mean" {
  assert mean(&[2, 4, 9]) == 5
}
```

<!-- spec:end -->

A trap ends the call into wasm at once: nothing after it runs, deferred calls included, and the host sees an error. Among what traps are a false `assert`, a range assignment that does not fit ([Filling and Copying](#filling-and-copying)), an integer division by zero ([4.1](#41-arithmetic-operators)), and a load or store outside memory; [9.7](#97-traps) lists them all.

---

## 6. Pattern Matching

A pattern is written where a value is taken apart or tested. There are two kinds. A binding pattern names the parts of a value, after `let` or in an assignment through a pattern; it never fails. A variant pattern tests an enum value, after `if let` or `elif let`, and the branch runs only where the value is that variant. `if let` and `elif let` also take one name, or `_`, for an optional or a checked index ([6.3](#63-if-let-bindings)). There is no `match`: it was removed, and an `if` chain does what it did ([1.4](#14-reserved-keywords)). Patterns in function signatures are designed and not implemented, and refused where they are written.

### 6.1 Pattern Forms

**Binding patterns**, after `let` ([3.3](#33-variables)) and in an assignment through a pattern ([4.5](#assigning-several-variables)):

| Pattern | Binds |
|---|---|
| `name` | the whole value (after `let` only: one variable is assigned with `x = v`) |
| `(p, q, ...)` | the elements by position, each to a pattern of its own: `(a, (b, c))` nests |
| `(f:)` | the field named `f`, to a variable named `f` |
| `(f: name)`, `(f: _)` | the field named `f`, to `name`, or to nothing |
| `_` | nothing: a part it skips |

A pattern by name binds the fields it names, in any order, and leaves the others; a name the struct does not have is `field 'size' not found in Header`. By-position and by-name parts can be mixed, and a part by position takes the field at its own place in the pattern, counting the parts by name before it: in `let (x, y:) = p`, `x` is the first field and `y` the field named `y`, and in `let (count:, v) = h` for the `Header` below, `v` is the second field, `version`. So write the parts by position first. A pattern with a part by name takes the fields it names and those its parts by position are at, so it may leave fields out. Give each field one part: where two take one, as in `let (y:, b) = q` for a `q: (x: i32, y: i32)`, it is `field 'y' of (x: i32, y: i32) is taken by two parts of the pattern`. In a pattern, parentheses always make a pattern by position, also around one name: `(x)` takes apart a tuple of one field, so `let (x) = pair()` for a pair is `tuple has 2 fields, but pattern has 1: ...`; write `let (x, _) = pair()` to bind the first element, and `(q, _) = pair()` to assign `q` from it. `let (x) = 5:u32` is `cannot destructure non-tuple type: u32` (in an expression, `(x)` is grouping, [2.7](#27-tuple-types)). Several names after `let` are written in parentheses: `let a, b = v` is `a let takes several names in parentheses: let (a, b) = v`. After `f:` comes a name, or `_` for a field that binds nothing, not a pattern: `let (pos: (x:, y:)) = b` is a syntax error (bind `pos`, then take it apart with another `let`). `_` is a part that binds nothing, and a pattern by position has a part for each field, `_` for one it skips ([6.4](#64-let-destructuring)). A constructor pattern, `let Point(x, y) = p`, is not implemented: it is a syntax error ([6.4](#64-let-destructuring)).

<!-- spec:begin compile -->

```ents
type Header = (magic: u32, version: u16, count: u16)

test "a pattern by name binds the fields it names" {
  let h = Header(0x7f, 2, 40)
  let (count: n, magic:) = h          // two of the fields, in any order
  let (m, version:) = h               // m is the field at place 0, magic
  assert n == 40 && magic == 0x7f
  assert m == 0x7f && version == 2
}
```

```ents
type Header = (magic: u32, version: u16, count: u16)

func f(h: Header) -> u16 {
  let (size:) = h
  return 0
}
```

```errors
field 'size' not found in Header
```

<!-- spec:end -->

**Variant patterns**, after `if let` and `elif let`, on an enum ([Variant Patterns](#variant-patterns)):

| Pattern | Matches |
|---|---|
| `Red`, `Rgb` | that variant; a payload variant's name alone binds nothing |
| `Rgb(r, g, b)`, `Rgb(r, _, _)` | that variant, its fields by position: one part for each field, each a name, bound to that field, or `_` |
| `Rgb(r:, b: blue)`, `Hsl(l:)`, `Hsl(l: _)` | that variant, its fields by name: `f:` binds the field `f` to a variable `f`, `f: name` binds it to `name`, `f: _` binds nothing; any of the fields, each once, in any order |

A literal is no pattern: a number, a codepoint or a bool is compared with `==` in an `if` or `elif` condition. A struct constructor pattern, `if let Point(x, y) = p`, is not implemented and refused (`if let cannot compare a struct pattern yet: take it apart with let (x, y) = p`).

### 6.2 Patterns in Function Signatures

> **Not implemented.** A parameter is `name: Type`, or a type alone for a parameter with no name ([3.4](#34-functions)). The parser reads a type followed by parentheses as a generic type applied to arguments, so a signature written with a pattern is refused.

The design gives a function's input and output as patterns, so that a signature can take a struct apart into its fields:

```ents
// Not implemented: the bindings would be x, y, d and a.
func to_polar CartesianPoint(x, y) -> PolarPoint(d, a)
```

A function takes the struct whole and takes it apart in its body:

<!-- spec:begin compile -->

```ents
type CartesianPoint = (x: f64, y: f64)

func distance(p: CartesianPoint) -> f64 {
  let (x:, y:) = p
  return sqrt(x * x + y * y)
}

test "a parameter is a name and a type" {
  assert distance(CartesianPoint(3.0, 4.0)) == 5.0
}
```

```ents
type CartesianPoint = (x: f64, y: f64)

func first CartesianPoint(x, y) -> f64 => x
```

```errors
'CartesianPoint' is not a generic type
unknown identifier 'x'
```

<!-- spec:end -->

### 6.3 If-Let Bindings

`if let name = value { ... }` runs its first branch when `value` has a value, with `name` bound to it: an optional pointer or slice that is not none, or an index, range or element address that is in range. `elif let name = value { ... }` does the same in the place of an `elif`. What they check, the type of the binding, where the binding is seen, and how they work as a value are in [`if let` Bindings](#if-let-bindings).

The pattern of an `if let` or `elif let` is one name, `_`, or a variant pattern of an enum (below). `_` binds nothing: `if let _ = xs[i]` only tests that `i` is in range, with no load and no variable. Any other pattern is a syntax error, a literal and a tuple alike; refused are a struct constructor pattern (`if let cannot compare a struct pattern yet: take it apart with let (x, y) = p`) and, after a name, a value with nothing to check (`if let requires an optional expression or bounds-checked index`), in an `elif let` as in an `if let`, where the error is reported at its `elif`.

<!-- spec:begin compile -->

```ents
data names = ["ab", "cde"]

// The length of the name at i, else of the one at j, else 0.
func either(i: u32, j: u32) -> u32 {
  if let a = names[i] {
    return a.len
  }
  if let b = names[j] {
    return b.len
  }
  return 0
}

test "if let binds one name" {
  assert either(1, 0) == 3
  assert either(7, 0) == 2
  assert either(7, 9) == 0
}
```

```ents
data cells = [7:u32, 8, 9]

func c(n: u32) -> u32 {
  if let m = n {
    return m
  }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index
```

A literal and a tuple pattern are syntax errors after `if let`:

```ents
data cells = [7:u32, 8, 9]

func b(i: u32) -> u32 {
  if let (x, y) = cells[i] {
    return x
  }
  return 0
}
```

```errors
Line 4, col 10
```

An `elif let` is checked as an `if let` is, and its binding is seen in its own branch only, not in the branches after it nor after the `if`. Its binding cannot take the name of a variable seen there, as an `if let`'s cannot, and the error is the `if let` binding's, which ends with where the name was first declared ([3.3](#33-variables)):

```ents
data cells = [7:u32, 8, 9]

func b(c: bool, n: u32) -> u32 => if c { 1 } elif let m = n { m } else { 0 }

func d(c: bool, i: u32) -> i32 => if c { 1 } elif let v = cells[i] { 2 } else { v }

func e(c: bool, p: ?*u32) -> u32 {
  let t: u32 = 4
  if c {
    return 1
  } elif let t = p {
    return t.*
  }
  return t
}
```

```errors
if let requires an optional expression or bounds-checked index
unknown identifier 'v'
't' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 8:7)
```

<!-- spec:end -->

#### Variant Patterns

`if let P = value { ... }` and `elif let P = value { ... }` also take a variant pattern ([6.1](#61-pattern-forms)): `Red`, `Rgb`, `Rgb(r, g, b)`, `Rgb(r, _, _)`, `Hsl(l:)`. The value must be an enum ([2.9](#29-enum-types-algebraic-data-types)), and the pattern's variant is looked up among the variants of the value's enum, whatever else the module declares. The branch runs where the value is that variant, with the names bound to its fields; otherwise the `elif` and `else` branches go on as for any `if let`. A name in a variant pattern is of the type of the field it binds: a `u8` for `Rgb(r, g, b)`, a `*Color` for `Darker(c)`. It is a copy, set from the value's slots at the start of its branch ([Stack Representation](#stack-representation)): assigning it changes nothing else. The names are `if let` bindings ([`if let` Bindings](#if-let-bindings)): seen in their branch only, as a `let` in it is; never the name of a variable seen there, nor of a global, `def` or `data` block (`'b' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 3:18)`), nor of another name of the pattern; free again after the branch. A `def`'s name is the `def` everywhere, the branch too, as the parser puts the `def`'s value in for each use of it ([3.1](#31-definitions-def)). With an `else`, the chain gives a value as any `if` does. It narrows nothing.

- The value is evaluated once, when its branch is tried: a variable's read is read where it is, any other value goes into scratch locals, and a value in memory is loaded whole first ([Memory Representation](#memory-representation)). Each `elif let` evaluates its own value.
- One `if let` tests one thing: a value that needs a bounds check is not resolved by a variant pattern. With `xs: []Color` and an unchecked `i`, `if let Grey(b) = xs[i]` is `runtime index on []Color requires 'if let' or '??'`: write `if let c = xs[i] { if let Grey(b) = c { ... } }`, or `xs[i] ?? Red`.
- A name on an enum value is `if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c` (the value's name where it is a plain name, else `...`), and a variant pattern on a value that is no enum is `cannot take u32 apart with the variant pattern Grey: only an enum has variants`; on a pointer to one, `cannot take *Color apart with the variant pattern Grey: take apart what it points to, p.*`.

Every rule of a variant pattern is checked, each where it is broken, at its branch:

- **The names are the value's**: `Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker`.
- **A part is a name or `_`**, nothing else: `Grey(0)` and `Darker(Grey(b))` are syntax errors. Compare a field in the branch. So a variant pattern never fails once its variant matches.
- **All by position or all by name**: `Rgb(r, b:)` is `a variant pattern takes its parts all by position or all by name`. By position, the count is the field count: `Rgb(r, g)` is `Rgb has 3 fields, but the pattern has 2: give each a name or _`. By name, an unknown field is `field 'x' not found in Hsl, whose fields are h, s and l`, or, for a payload whose fields have no names, `field 'level' not found in Grey2, whose fields have no names: give the parts by position`; a field taken twice is `Hsl: field 'h' is given twice`.
- **A unit variant has nothing to take apart**: `Red(x)` is `Red is a unit variant: its pattern is Red, without parentheses`.

A refused pattern still declares, in its branch, every name it would bind, each as a refused value, so its uses add no error of their own.

It compiles to the test of the tag, `(if (i32.eq tag (i32.const k)) (then bindings branch) (else ...))`, an `elif let` in the `else` of the branch before it.

<!-- spec:begin compile -->

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8) }

global tried: u32 = 0

func shade(color: Color) -> u8 {
  if let Rgb(r, g, b) = color {
    return max(r, max(g, b))
  } elif let Hsl(l:) = color {
    return l
  } elif let Red = color {
    return 255
  }
  return 0
}

func grey_of(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(g:) = c { g } else { 0 }

// Counts its calls, and gives a Hsl.
func next() -> Color {
  tried += 1
  return Hsl(1, 2, 3)
}

// next() is called only when c is not a Grey.
func lazy(c: Color) -> u8 => if let Grey(b) = c { b } elif let Hsl(h:) = next() { h } else { 0 }

data cells = [Red, Grey(40)]

func at(i: u32) -> u8 {
  if let c = cells[i] {
    if let Grey(b) = c {
      return b
    }
  }
  return 0
}

test "if let and elif let test a variant" {
  assert shade(Rgb(1, 9, 3)) == 9 && shade(Hsl(0, 0, 70)) == 70 && shade(Red) == 255 && shade(Grey(5)) == 0
  assert grey_of(Grey(7)) == 7 && grey_of(Rgb(1, 2, 3)) == 2 && grey_of(Red) == 0
  assert lazy(Grey(4)) == 4 && tried == 0
  assert lazy(Red) == 1 && tried == 1
  assert at(1) == 40 && at(0) == 0 && at(5) == 0
}
```

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }
enum Color2 { Rgb2(r: u8, g: u8, b: u8), Grey2(u8) }

func errs(c: Color, b: u8) -> u8 {
  if let North = c { return 1 }
  elif let Rgb(r, g:) = c { return r }
  elif let Rgb(r, g) = c { return r }
  elif let Red(x) = c { return x }
  elif let Hsl(x: q) = c { return q }
  elif let Hsl(h:, h:) = c { return h }
  elif let Rgb(r, r, _) = c { return r }
  elif let Grey(b) = c { return b }
  return 0
}

func pos(c: Color2) -> u8 => if let Grey2(level: x) = c { x } else { 0 }
func ptr(p: *Color) -> u8 => if let Grey(v) = p { v } else { 0 }
func num(x: u32) -> i32 => if let Foo = x { 1 } else { 2 }

func d(c: Color) -> u8 {
  if let x = c {
    return 1
  }
  return 0
}

func g(xs: []Color, i: u32) -> u8 {
  if let Grey(v) = xs[i] {
    return v
  }
  return 0
}
```

```errors
Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker
a variant pattern takes its parts all by position or all by name
Rgb has 3 fields, but the pattern has 2: give each a name or _
Red is a unit variant: its pattern is Red, without parentheses
field 'x' not found in Hsl, whose fields are h, s and l
Hsl: field 'h' is given twice
'r' is already declared: an if let binding cannot reuse the name of another in its pattern
'b' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 4:21)
field 'level' not found in Grey2, whose fields have no names: give the parts by position
cannot take *Color apart with the variant pattern Grey: take apart what it points to, p.*
cannot take u32 apart with the variant pattern Foo: only an enum has variants
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c
runtime index on []Color requires 'if let' or '??'
```

<!-- spec:end -->

**Every variant, taken apart.** An `if let` chain with no `else`, whose every branch, the `if` and each `elif`, is an `if let` or `elif let` with a variant pattern on the same variable (a plain name: the same parameter, `let` or other variable each time), and whose patterns name every variant of its enum between them, always runs one of its branches. Such a chain is the way to take an enum apart, variant by variant:

- it has a value, as an `if` with an `else` does ([5.1](#51-conditionals)): each branch gives one, or exits, and they widen to one type;
- it exits where every branch exits: a function whose body ends with it, each branch returning, needs no `return` after it ([3.4](#34-functions)).

A chain that leaves a variant out, or that tests another value in one of its branches (`h.c` is a field, not a variable, so it is no such chain), or that has a condition of another kind among its branches, is an ordinary `if` without an `else`: it has no value (`this if has a value only where one of its branches runs, and it takes no 'Rgb': add an elif let for it, or an else` where only variants are missing, else `cannot assign () to u8`), and a function that ends with it can reach its end (`a block body returns with 'return x'; for a single expression write '=> x'`). Add the missing variant, or an `else` for the rest. A variant named by two branches runs the first, and the later one gets the warning `'Red' is taken by an earlier branch: this one never runs`. Several missing variants are listed together: `... it takes no 'Blue', 'Green': add an elif let for each, or an else`.

Every variant is tested, the last one too: a tag no variant has (one a host gave, or bytes written as bytes, [Memory Representation](#memory-representation)) runs no branch. The exception is an enum of two variants, whose tag is tested as a bool, as `bool` and `?*T` are, with no compare: 0 is the first variant and any other tag the second, so `if let At(i) = f()` on an `enum Found { Missing, At(i: u32) }` is one `if` on the tag, as on the `bool` of a `(bool, u32)`; a tag no variant has is then the second variant. Where the branches of a chain with no `else` name every variant, that traps (`unreachable`), whether the chain is used as a value or as a statement; a chain that leaves out a variant goes on after it. An `else` takes every value the branches before it did not, such a tag too.

<!-- spec:begin compile -->

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }

func describe(c: Color) -> []u8 {
  if let Red = c {
    return "red"
  } elif let Blue = c {
    return "blue"
  } elif let Green = c {
    return "green"
  } elif let Rgb(r, _, b) = c {
    return if r > b { "reddish" } else { "bluish" }
  } elif let Hsl = c {
    return "hsl"
  } elif let Grey = c {
    return "grey"
  } elif let Darker(c: inner) = c {
    return describe(inner.*)
  }
}

func level(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(r:) = c { r } elif let Red = c { 255 } elif let Blue = c { 0 } elif let Green = c { 0 } elif let Hsl(l:) = c { l } elif let Darker = c { 0 }

func light(c: Color) -> u8 {
  if let Rgb(r:, g:, b:) = c { return max(r, max(g, b)) }
  elif let Hsl(l:) = c { return l }
  elif let Grey(b) = c { return b }
  elif let Darker(c: inner) = c { return light(inner.*) / 2 }
  elif let Red = c { return 128 }
  elif let Blue = c { return 128 }
  elif let Green = c { return 128 }
}

data base = [Grey(100), Rgb(1, 2, 3)]

test "a chain that names every variant" {
  assert describe(Green).len == 5
  assert describe(Rgb(200, 0, 10)).len == 7 && describe(Rgb(0, 0, 10)).len == 6
  assert describe(Darker(&base[1])).len == 6
  assert light(Blue) == 128 && light(Rgb(10, 200, 30)) == 200 && light(Hsl(0, 0, 77)) == 77
  assert light(Darker(&base[0])) == 50
  assert level(Hsl(0, 0, 9)) == 9 && level(Red) == 255
}
```

```ents
enum Light { Red, Yellow, Green }

func wait(l: Light) -> u32 => if let Red = l { 30 } elif let Yellow = l { 3 } elif let Red = l { 99 } elif let Green = l { 0 }

test "a variant runs the first branch that names it" {
  assert wait(Red) == 30 && wait(Yellow) == 3 && wait(Green) == 0
}
```

```warnings
'Red' is taken by an earlier branch: this one never runs
```

```ents
enum Dir { North, East, South, West }

data raw = mut [9:u8, 2]

func safe(d: Dir) -> u32 => if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let West = d { 4 } else { 5 }

test "an else takes a tag no variant has" {
  let p = (&raw[1]) as *Dir
  let q = (&raw[0]) as *Dir
  assert safe(p.*) == 3 && safe(q.*) == 5
}
```

```ents
enum Found { Missing, At(i: u8) }

data bytes = mut [0:u8, 0, 1, 7, 9, 7]

func pos(f: Found) -> u32 => if let At(i) = f { i } else { 99 }

test "an enum of two variants tests its tag as a bool" {
  assert pos(Missing) == 99 && pos(At(3)) == 3
  assert pos(((&bytes[0]) as *Found).*) == 99
  assert pos(((&bytes[2]) as *Found).*) == 7
  assert pos(((&bytes[4]) as *Found).*) == 7      // tag 9: the second variant
}
```

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
type Held = (c: Color)

func missing(c: Color) -> i32 => if let Red = c { 1 } elif let Blue = c { 2 }

func field(h: Held) -> u8 => if let Red = h.c { 1 } elif let Blue = h.c { 2 } elif let Rgb = h.c { 3 }

func ends(c: Color) -> u8 {
  if let Red = c { return 1 } elif let Blue = c { return 2 }
}
```

```errors
this if has a value only where one of its branches runs, and it takes no 'Rgb': add an elif let for it, or an else
cannot assign () to u8
a block body returns with 'return x'; for a single expression write '=> x'
```

<!-- spec:end -->

The chain compiles to nested wasm `if`s, the first branch outermost, each testing the tag; the `then` of a branch starts by setting its names from their slots; with no `else`, the innermost `else` of a chain that names every variant is `unreachable`, but for an enum of two variants, where the last branch is that `else`, with no test. A chain longer than 64 branches, or one that would nest too deep, is written flat instead ([11.3](#113-control-flow-instructions)):

<!-- spec:begin compile -->

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }

export func red_part(c: Color) -> u8 => if let Red = c { 255 } elif let Rgb(r, _, _) = c { r } elif let Grey(b) = c { b } else { 0 }
```

<!-- spec:end -->

```wat
(func $red_part (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32) (result i32)
  (local $r i32)
  (local $b i32)
  (if (result i32) (i32.eq (local.get $c_tag) (i32.const 0))
  (then (i32.const 255))
  (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 3))
  (then (local.set $r (local.get $c_0)) (local.get $r))
  (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 5))
  (then (local.set $b (local.get $c_0)) (local.get $b))
  (else (i32.const 0)))))))
)
```

### 6.4 Let Destructuring

`let` and an assignment through a pattern take a value apart with a binding pattern ([6.1](#61-pattern-forms)): by position, by field name, nested by position. A `let` declares the variables ([3.3](#33-variables)); a pattern without `let` assigns variables that exist ([4.5](#assigning-several-variables)). Both take apart tuples, structs and the several results of a call. They do not take apart a slice (`cannot destructure non-tuple type: []u8`: read its `.ptr` and `.len`) or a pointer (`cannot destructure non-tuple type: *Point`): take apart what the pointer points at, `let (x, y) = p.*`. The whole value is computed before any variable is given its part.

**Every part, and `_`.** A pattern by position has a part for each field of what it takes apart, no more and no fewer: `let (a, b) = triple()`, for a function with three results, is an error, as `let (a, b, c, d) = triple()` is. A part that binds nothing is written `_`: `let (_, b, _) = triple()`, `let (q, _) = divmod(n, 5)`, `(x, _) = p`. `_` is no name: it can be written several times and nothing reads it. It is also a loop variable that binds nothing, `for _ in n`, `for _, x in xs`, `for _, _ in xs`, and the name of an `if let` or `elif let` that only tests, `if let _ = xs[i]`. Its value is computed and dropped: no local holds it, and an element that is `_` is not loaded. `let _ = v`, and a value as a statement, compute `v` for what it does, its calls and its traps, in order: `let _ = p[i & 1]` still loads the element, which traps where `p` points outside memory, unless `p` is `data`, where it cannot. In an assignment through a pattern, the parts that name variables take their types as in any assignment, and a `_` takes the type its part of the value has by itself: with `a: i64`, `(a, _) = (1, 2)` gives `a` the `i64` 1. A global needs a name: `global _ = 1` is `a global needs a name: _ binds nothing`. Fewer parts are `tuple has 3 fields, but pattern has 2: a pattern by position has a part for each field, _ for one it skips`, more are `tuple has 3 fields, but pattern has 4`, and two parts that take one field are `field 'y' of Point is taken by two parts of the pattern`. A pattern by name alone takes the fields it names.

<!-- spec:begin compile -->

```ents
type Point = (x: f64, y: f64)
type Segment = (a: Point, b: Point)

func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)

func length2(s: Segment) -> f64 {
  let (a:, b: end) = s               // by name: a, and b bound as end
  let (x0, y0) = a                   // by position
  let (x:, y:) = end
  return (x - x0) * (x - x0) + (y - y0) * (y - y0)
}

test "let takes a value apart" {
  let (q, r) = divmod(17, 5)         // by position
  let (a, (b, c)) = (1, (2, 3))      // nested
  assert q == 3 && r == 2
  assert a + b + c == 6
  assert length2(Segment(Point(1.0, 1.0), Point(4.0, 5.0))) == 25.0
}

func triple() -> (u32, u32, u32) => (1, 2, 3)

test "_ binds nothing" {
  let (_, b, _) = triple()
  let (q, _) = divmod(17, 5)
  let x: f64 = 0.0
  (x, _) = Point(2.0, 3.0)
  let t: u32 = 0
  for _ in 4 { t += 1 }
  for _ in 2 { for _ in 3 { t += 1 } }
  for _, v in &[5:u32, 6] { t += v }
  for _, _ in &[1.5, 2.5] { t += 1 }
  assert b == 2 && q == 3 && x == 2.0
  assert t == 23
}

test "the other parts of an assignment keep their types" {
  let a: i64 = 0
  let w: u8 = 0
  (a, _) = (1, 2)
  (a, (w, _)) = (a + 1, (3, 4))
  (a, _) = if w == 3 { (5, 1) } else { (6, 2) }
  assert a == 5 && w == 3
}

func either(c: bool, x: i32, y: u32) -> (a: i64) {
  (a, _) = if c { (x as i64, 1) } else { (y, 2) }         // y widens to the other branch's i64
  (a, _) = if c { (a, 1:u8) } else { (a, 300:u16) }
}

func nested(c: bool, x: i32, y: u32) -> i64 {
  let a: i64 = 0
  let b: i64 = 0
  (a, (b, _)) = if c { (1, (x as i64, 1)) } else { (2, (y, 2)) }
  return a + b
}

func bound(p: ?*u8, x: i32, y: u32) -> (a: i64) {
  (a, _) = if let q = p { (x as i64, q.*) } else { (y, 0:u8) }       // q is seen in its branch
}

func stops(stop: bool, c: bool, x: i32, y: u32) -> (a: i64) {
  (a, _) = if stop { return 0 } elif c { (x as i64, 1) } else { (y, 2) }   // a branch that exits gives nothing
}

data nine = [9:u8]

test "a _ beside branches that differ" {
  assert stops(true, true, -3, 4) == 0 && stops(false, true, -3, 4) == -3 && stops(false, false, -3, 4) == 4
  assert nested(true, -3, 4) == -2 && nested(false, -3, 4) == 6
  assert bound(nine as *u8, -3, 4) == -3 && bound(none, -3, 4) == 4
  assert either(true, -3, 4) == -3
  assert either(false, -3, 4) == 4
}
```

```ents
global _ = 1
```

```errors
a global needs a name: _ binds nothing
```

```ents
func triple() -> (u32, u32, u32) => (1, 2, 3)
type Point = (x: i32, y: i32)

func short() -> u32 {
  let (a, b) = triple()
  return a + b
}
func long() -> u32 {
  let a: u32 = 0
  let b: u32 = 0
  let c: u32 = 0
  let d: u32 = 0
  (a, b, c, d) = triple()
  return a
}
func twice(p: Point) -> i32 {
  let (y:, b) = p
  return y + b
}
func first() -> u32 {
  let (x) = triple()
  return x
}
```

```errors
tuple has 3 fields, but pattern has 2: a pattern by position has a part for each field, _ for one it skips
tuple has 3 fields, but pattern has 4
field 'y' of Point is taken by two parts of the pattern
tuple has 3 fields, but pattern has 1: a pattern by position has a part for each field, _ for one it skips
```

<!-- spec:end -->

> **Not implemented:** a constructor pattern, `let Point(x, y) = p`, is a syntax error. Write `let (x, y) = p`, or `let (x:, y:) = p` to take the fields by name.

---

## 7. Modules

A program is one or more source files, and each file is a *module*. The file given to the compiler is the *entry module*; the program is the entry module and every module it imports, directly or through others, and it compiles to one WebAssembly module. A module takes what it needs from outside through imports, from the host or from another source file, and offers what it has through exports.

Each function, global and `data` declaration of each module of the program is in the output, whether anything uses it or not. A generic is the exception: only its instances are, one for each set of compile-time arguments the program uses ([8.4](#84-instances)). An optimized build (`encantis wasm -O` or `--release`) can remove what nothing uses; an unoptimized one keeps it all. So a library that should cost a program nothing it does not use keeps its ordinary functions apart from its generics, in files of their own: `lib/fixedvec.ents` and `lib/ring.ents` hold generics only and import nothing, and the helpers that allocate them on the stack of `lib/stack.ents` are in `lib/fixedalloc.ents`, so a program that does not import that file has none of the stack.

### 7.1 Imports

An import names a module, then the name of each thing it takes from it and that thing's declaration:

```text
import "module" "name" Item

import "module" (
  "name" Item
  "name"                                       its name alone, from a source module only
  ...
)

Item = func local(parameters) -> results        a function; local and -> results may be left out
     | global local: Type                       a global
     | def local                                a def, from a source module only
     | type Name = Type                         a type, from a source module only
     | func Name(comptime parameters) -> type   a generic type, from a source module only
```

- The first string is the module. A string that starts with `./`, `../` or `/` names a source file (below); any other string is a module of the host, `"env"` or `"wasi_snapshot_preview1"` for instance, and is passed to the host as it is written.
- The second string is the name the other side exports. `local` is the name the thing has in this module. The two may differ, so an import renames. Without a local name (`"now" func() -> f64`) the local name is the import's; one that is not an identifier, such as `"console.log"`, then cannot be called, so give it a local name. In WAT such an import is named with a `%` before its name, each character a WAT name cannot hold written as `%XX` (`$%console.log`, `$%two%20words`), a name no declaration has: a nested function `log` of a function `console` is `$console.log`.
- The declaration is written as one in the module would be, without a body: a function's parameters and results as in [3.4](#34-functions) (a host function's parameters may be types without names, `func(i32, i32)`), a global's type after a colon, with no value.
- The grouped form takes one or more items, one after another, with no commas between them, each with its name: `import "env" (func now() -> f64)` is `an import names what it imports: write '"now" func now(…)'`. An import, like a declaration, can span lines.
- What another source file exports is imported by its name alone, `import "./util" ("add" "limit")`: what it is and its types are what that file declares ([Source modules](#source-modules)).
- An import stands at module level, anywhere in the file, and its names are module-level names like those the module declares: they can be used above the import, and a `let` can take an imported function's, which it hides, but not an imported global's (`'width' is already declared in this scope`). An import inside a `test` block is part of the program only when the tests are built, and only for the files whose tests are run ([Tests](#12-tests)).

A local name is one function, as a name the module declares is ([One Function per Name](#one-function-per-name)): two imports under one local name are an error (`'log' is already declared`), unless they import the same function of another source module again. The same import can be taken twice under two local names.

#### Host imports

A function or global imported from the host is a wasm import, of the module and name written. Its declaration is the whole contract: the host must provide a function or global of that wasm type, as [7.2](#72-exports) says each Encantis type is held. A function is called like any other. A host that reads or writes what a pointer or slice points to, a string given to `log` here, needs the memory exported ([7.3](#73-memory-declarations)):

<!-- spec:begin compile -->

```ents
// The host's "console_log" is called log here
import "env" "console_log" func log(msg: []u8)

// Several items from one module, one after another
import "env" (
  "now" func() -> f64              // called now(): no local name, so the import's
  "columns" global columns: u32
)

// The host reads the strings given to log
export memory

// Logs whether the frame that began at `start` took too long
export func end_frame(start: f64) {
  log(if now() - start > 16.0 { "slow frame" } else { "frame" })
}

// The row of cell i on a screen `columns` cells wide
export func row(i: u32) -> u32 => i / columns
```

<!-- spec:end -->

A generic cannot be imported from the host: `a host import cannot have comptime parameters`.

A value that comes in from the host, as an imported function's result or an imported global's value, is taken as its wasm value: nothing checks that a `u8` is below 256 or a `bool` is 0 or 1. The host has to give values of the declared types. A pointer or slice an imported function returns is the exception: what it points at is checked to lie in memory, as an exported function's parameter is ([What the host sees](#what-the-host-sees)). A pointer or slice in an imported global is trusted like any other value of one: nothing checks that it isn't 0, or that what it points at lies in memory, when the module starts or where it is read. A module built with `--check-host` checks an imported function's result to be of its type as well, though not an imported global's value.

A global imported from the host is the host's, given once when the module starts, so it is read-only: assigning it, a field or an element of it, with `=`, a compound assignment or a pattern, is an error. What it points to is not the global: a `*mut` global imported from the host can be written through. A global of several wasm values is imported as one wasm global per value, named as [7.2](#72-exports) says: `size` below is the host's `size_w` and `size_h`.

<!-- spec:begin compile -->

```ents
type Size = (w: i32, h: i32)
import "env" (
  "width" global width: i32
  "size" global size: Size
  "cells" global cells: *mut [4]i32
)

func a() { width = 1 }
func b() { width += 1 }
func c() { size.h = 2 }
func d() { (width, _) = (3, 4) }
func e() { cells[0] = width + size.w }
```

```errors
cannot assign to 'width': a global imported from the host is read-only
cannot assign to 'width': a global imported from the host is read-only
cannot assign to 'size': a global imported from the host is read-only
cannot assign to 'width': a global imported from the host is read-only
```

<!-- spec:end -->

#### Source modules

A module string that starts with `./`, `../` or `/` names another source file: a path from the directory of the importing file (`/`: from the root of the file system), to which `.ents` is added unless it ends in `.ents`. What is imported is what that file exports ([7.2](#72-exports)), and the two are compiled into one wasm module: a call of an imported function is a direct `call`, and an imported global is the other module's global itself, read and written as any global is. Imported under two names it is one variable with two names: what is assigned to one is what the other reads.

Each file is one module, however many modules import it and however they write its path, through a symbolic link too (the module is named by the path it was first read by): its globals and its data exist once in the program.

An import gives the name of what it takes, in quotes. The name alone, `"calls"`, is all it needs: a function, a global, a def, a generic, a type or a variant is imported as the other file declares it, under its own name. A declaration after the name, as a host import has, gives it another name here:

<!-- spec:begin compile -->

```ents
// stats.ents
export global calls: u32 = 0

// How many times c occurs in s
export func count(s: []u8, c: u8) -> (found: u32) {
  found = 0
  calls += 1
  for b in s {
    if b == c { found += 1 }
  }
}

test "count" {
  assert count("banana", 'a') == 3
  assert calls == 1
}
```

```ents
// main.ents
import "./stats" (
  "count" func count_of(s: []u8, c: u8) -> u32
  "calls"
)

export func lines(text: []u8) -> u32 => count_of(text, '\n') + 1
export func reset() { calls = 0 }

test "lines" {
  assert lines("a\nb\nc") == 3
  assert calls == 1
  reset()
  assert calls == 0
}
```

<!-- spec:end -->

A name alone is exactly that import with the declaration written out: the same wasm, the same errors. It goes in the parentheses, also where it is the only one, since without them the module's next declaration would read as its own: `import "./stats" "calls"` is ``a name imported alone goes in parentheses: import "./stats" ("calls")``. It is the thing's name in this module too, so it has to be one: `"max-items"` needs a declaration (`"max-items" def max_items`), and so does a type exported by a name that starts with a lower case letter, or anything else by one with an upper case letter. An editor shows the declaration where the name is hovered. A host import always writes its declaration, since only the host knows what the name is.

A declaration an import does write is written as the export is. When the program is checked, the types a function's import writes (of its parameters and results) and those a global's import writes are checked against the export's, and a difference is an error at the import that shows both: an import that writes `"tally" func tally(x: u32) -> u64` for an export `tally() -> u32` is `import 'tally' of './util' writes func(x: u32) -> u64, but the module exports func() -> u32`. Parameter names are not compared. An import can write `(a: u32)` for the parameter `(x: u32)`. What is imported is the export, with its own signature. If a function's signatures disagree, the checker reports the mismatch at each import that writes it, a second import of the same function in a file or a test block included, and checks the calls of each against the signature it wrote. The signature of a generic, and the parameters of a generic type, are not compared, but for the classes of a generic function's type parameters ([8.3](#83-requirements)), which a file checked alone holds its calls to: an import that writes `comptime T: type` for an export's `comptime T: ord` is `import 'larger' of './lib' writes comptime T: type, but the module declares comptime T: ord`, and one that leaves a type parameter out, or writes no comptime parameter at all, is an error too. Otherwise one that writes `"Bag" func Bag(comptime T: type, comptime U: type) -> type` for an export with one parameter is applied as the export is, `Bag(u32)`. The kind must match, and the name must be exported:

| Mistake | Error |
|---|---|
| A name the module does not export | `'add' is not exported from './util'` |
| Types other than the export's | `import 'add' of './util' writes func(a: u32) -> u32, but the module exports func(a: u32, b: u32) -> u32` |
| `func` for a global or a generic type | `'counter' in './util' is not a function` |
| `global` for a function or a generic | `'add' in './util' is not a global` |
| `def` for anything but a def | `'add' in './util' is not a def` |
| `func Name(...) -> type` for anything but a generic type | `'add' in './util' is not a generic type` |
| A name alone that can't be one here | `"max-items" can't be a name here: give it one in its declaration, as in "max-items" def its_name` |
| A name alone of the host | `"log" of the host needs its declaration, as in "log" func log(x: i32): only the host knows what it is` |
| A path that names no file | `Module not found: /home/me/app/util.ents` |
| Modules that import each other, directly or through others | `Import cycle detected: a.ents → b.ents → a.ents` |

The source modules of a program form a graph without cycles: when two modules need each other, what both need goes into a third that each imports.

A `def` is imported as `"stone"`, or as `"stone" def rock` under another name: its value stays where it is declared, and the import is that constant. It stands wherever a def of the module can ([3.1](#31-definitions-def)), in a type above its import too, and each use is the value, as a use of a def of the module is: a literal where one is wanted (`data top = mut stone`, `&stone`), and the same wasm, with nothing in it for the export or the import. An untyped def takes the types its value takes where it is declared. The name is the importing module's: another declaration of it is an error, as for a def:

<!-- spec:begin compile -->

```ents
// blocks.ents
export def stone = 2
export def width = 16
export def cells = width * width
export "limit" def max_items = 300
```

```ents
// main.ents
import "./blocks" (
  "stone" "cells"
  "limit" def most
)

data map = mut [0:u8; cells]
data top = mut stone:u8

export func is_solid(i: u32#cells) -> bool => map[i] == stone
func room(items: u16) -> u16 => most - min(items, most)

test "the constants of another file" {
  map[7] = stone
  assert is_solid(7) && !is_solid(8)
  assert room(298) == 2 && top.* == 2
}
```

<!-- spec:end -->

The host has no def to give: `import "env" "x" def x` is `a host import cannot be a def: its value is known only to the host, so import a global`.

#### Types of another file

An exported type is imported by its name, and is here what it is there: a struct's fields, an extern struct's layout, a slice, a number, a [brand](#across-modules-and-at-the-host). An imported type is only a name in this module: importing one compiles to nothing, and each file still exports only what it declares (`export type Spot = Point` passes an imported `Point` on, by a name of its own). A type that names others needs none of them imported: `Line` below is used without `Point`, and `line.a.x` is found.

An exported enum gives its own name and each of its variants', and each is imported by itself. `"Shape"` is the type. `"Circle"` is what builds a value of it, `Circle(r: 2.0)`, so a module imports the variants it makes. A pattern finds its variants in the value's enum ([Variant Patterns](#variant-patterns)), so taking a `Shape` apart needs neither name:

<!-- spec:begin compile -->

```ents
// shapes.ents
export type Point = (x: f32, y: f32)
export type Line = (a: Point, b: Point)
export enum Shape { Dot, Circle(at: Point, r: f32), Path([]Point) }

export func length(line: Line) -> f32 {
  let (dx, dy) = (line.b.x - line.a.x, line.b.y - line.a.y)
  return sqrt(dx * dx + dy * dy)
}

export func area(s: Shape) -> f32 => if let Circle(r:) = s { 3.0 * r * r } else { 0.0 }
```

```ents
// main.ents
import "./shapes" ("Line" "length" "Shape" "Circle" "area")

func points(s: Shape) -> u32 => if let Path(ps) = s { ps.len } else { 1 }

test "the types of another file" {
  let line = Line((0.0, 0.0), (3.0, 4.0))
  assert line.length() == 5.0 && line.b.x == 3.0
  let c = Circle(at: line.a, r: 2.0)
  assert area(c) == 12.0 && points(c) == 1
}
```

<!-- spec:end -->

A declaration written after the name gives the type another name here, `"Point" type Spot = (x: f32, y: f32)`, and has to be the type exported. An enum and its variants are imported by their names only: `type Form = Shape` in this module gives the enum another name, and a variant has none but its own. With `shapes.ents` as above:

| Mistake | Error |
|---|---|
| `"Point" type Spot = (x: f32, z: f32)` | `import 'Point' of './shapes' writes type Spot = (x: f32, z: f32), but the module exports (x: f32, y: f32)` |
| A type the file does not export | `'Hidden' is not exported from './shapes'` |
| A name that is no type, `"area" type Area = f32` | `'area' in './shapes' is not a type` |
| `Dot` as a value, where only `"Shape"` is imported | `unknown identifier 'Dot': it is a variant of Shape, and a variant is imported by its name too, as in import "./shapes" ("Dot")` |
| A type of the host's, `import "env" "Size" type Size = (w: u32, h: u32)` | `a type is imported from a source module, and 'env' is the host's: declare it here, type Size = (w: u32, h: u32)` |
| An import of a type in a `test` block | `a test imports no type: import Point at the top of the module` |

An imported type's name is one of the module's, and is declared once ([2.9](#how-variants-are-named)). Types are structural, so a module can also write a type out, or declare it again, and pass its values to the other module's functions. Import it instead: when the type changes, there is one declaration to change.

#### Names imported twice

Two imports under one local name are an error, also where the functions they import take different parameters:

<!-- spec:begin compile -->

```ents
import "../lib/set" (
  "hash_u32" func hash(k: u32) -> u32
  "hash_u64" func hash(k: u64) -> u32
)
```

```errors
'hash' is already declared
```

Each takes a name of its own, which can be its export name:

```ents
import "../lib/set" ("hash_u32" "hash_u64" "hash_bytes")

export func mix(id: u32, at: u64, name: []u8) -> u32 => hash_u32(id) ^ hash_u64(at) ^ hash_bytes(name)
```

<!-- spec:end -->

A generic function and a generic type are imported by their names too. Where one's declaration is written, a generic function's is its signature, comptime parameters included, and a generic type's the function it is, with no body: `func`, its upper-case name, its parameters and `-> type`. Both are the generics of the module that declares them ([8.8](#88-generics-across-modules)). A generic is renamed on import as a function is, which is how two libraries' generics of one name are used in one module: `lib/vec.ents` and `lib/fixedvec.ents` both have a `push`, and a generic's name is unique in its module, so a module that uses both imports one of them under another name:

<!-- spec:begin compile -->

```ents
import "../lib/fixedvec" (
  "FixedVec"
  "push" func fixed_push(comptime n: u32, comptime T: type, v: *mut FixedVec(n, T), x: T) -> bool
)
import "../lib/vec" ("Vec" "push")

data cells = mut [0:u32; 2]
data recent: *mut FixedVec(2, u32) = mut (0, cells)

// Adds x to both; false where the fixed one is full
export func add(all: *mut Vec(u32), x: u32) -> bool {
  all.push(x)
  return recent.fixed_push(x)
}

test "the fixed one fills up" {
  assert recent.fixed_push(1)
  assert recent.fixed_push(2)
  assert !recent.fixed_push(3)
}
```

<!-- spec:end -->

When a file is checked without the files it imports (the editor's web worker, a reference example), what an import writes is all there is of it: an imported function is the signature its import writes, and its calls are checked against that. A generic type is unknown there, and so is anything made of it, and so is a def's value: a file that imports one lists no errors, and has one warning, `imported generic types are resolved only when the program is checked` (`imported defs are ...`). So does a file that imports anything by its name alone (`imported names are ...`). The command line and the desktop editor check the program, every module with the modules it imports.

### 7.2 Exports

`export` before a declaration gives it a name outside the module. What can be exported is a function, a global, the memory ([7.3](#73-memory-declarations)), a `def`, a generic function or generic type, a type and an enum, which other source modules can then import. Defs, generics and types are for source modules only: the wasm has no export of them. A type is exported by its own name, and an enum by its own with each variant by its name ([7.1](#types-of-another-file)); `export "P" type Point = ...` is a syntax error. `data` and an import cannot be exported (a syntax error): a module shares data through a function or a global that holds its address.

The export name is the declaration's own name, and `"memory"` for the memory. `export "name"` before the declaration gives another name, any string, also one with a double quote, a backslash or a character outside ASCII (so can the names an import writes), as long as it is UTF-8 text: a byte that is part of no character is refused (`export "a\x80"`: ``an export's name is UTF-8 text: \x80 is no character of it``); the declaration keeps its own name in the module. Each export name is used once in a module. Any two exports of one name are refused at the second, as where `export "f"` gives a function another one's name (``export name 'f' is used twice: give one an explicit name, as in export "f_2" func k(...)``). An exported global of several values is exported under the name of each part (`size_w` and `size_h` for `size` below), and those names count as its exports: beside it, `export func size_w()` is `export name 'size_w' is used twice`:

<!-- spec:begin compile -->

```ents
// Exported as "add", its own name
export func add(a: i32, b: i32) -> i32 => a + b

// Exported as "area"; in the module it is still rect_area
export "area" func rect_area(w: u32, h: u32) -> u32 => w * h

// Any string, as "größe \"w\""
export "größe \"w\"" func width() -> u32 => 640

// Exported as "hash"; in the module it is hash_u32
export "hash" func hash_u32(k: u32) -> u32 => k * 0x9e3779b1

// A global the host can read and write, as "frames"
export global frames: u32 = 0

// A struct is one wasm global per field: "size_w" and "size_h"
export global size: (w: u32, h: u32) = (640, 480)

// The memory, as "memory"
export memory

test "exported functions are ordinary functions here" {
  assert add(2, 3) == 5
  assert rect_area(3, 4) == 12
  assert hash_u32(1) == 0x9e3779b1
  assert size.w * size.h == 307200
}
```

```ents
export func hash(k: u32) -> u32 => k * 0x9e3779b1
export "hash" func hash_u64(k: u64) -> u32 => hash(k to u32)
```

```errors
export name 'hash' is used twice: give one an explicit name, as in export "hash_2" func hash_u64(...)
```

```ents
export global size: (w: i32, h: i32) = (1, 2)
export func size_w() -> i32 => 1
```

```errors
export name 'size_w' is used twice
```

Two parts of one global can be given one name too, as a field `a_b` and a field `a` that holds `b`:

```ents
export global g: (a_b: u32, a: (b: u32, c: u32)) = (1, (2, 3))
```

```errors
export name 'g_a_b' is given to two parts of global 'g': rename one of the fields whose names make it
```

```ents
export "g" global a: u32 = 1
export "g" global b: (x: u32, y: u32) = (2, 3)
```

```errors
export name 'g' is used twice: give one an explicit name, as in export "g_2" global b
```

<!-- spec:end -->

An export name cannot begin with `test:`, which the test build gives the module's tests ([12.6](#126-the-test-host)), so no export of a module is ever named as one of its tests is. Only a name written in quotes can begin so, since a declaration's own name holds no `:`; the rule holds for every `export "..."`, of a function, a generic, a global or the memory, in every module of a program, tests or none. A name that merely starts with `test`, such as `test_xor` or `"test"`, is like any other:

<!-- spec:begin compile -->

```ents
export func test_xor(a: u32, b: u32) -> u32 => a ^ b
export "test:xor" func xor(a: u32, b: u32) -> u32 => a ^ b
```

```errors
export name 'test:xor' begins with 'test:', which the test build gives its tests: give it another name
```

<!-- spec:end -->

Only the entry module's exports reach the host. In a module that another imports, `export` makes a name importable and nothing more; the memory is the exception, since a program has one ([7.3](#73-memory-declarations)). An exported function is still an ordinary function of its module, called from it like any other.

A generic function or generic type is never exported to the host, since there is no one function of it (and nothing of a generic type exists at run time): its `export` makes it importable by other source modules, and in an entry module it emits nothing, so a library of generics compiles on its own to a module with none of them. To export an instance, write a wrapper: `export func push_u32(v: *mut Vec(u32), x: u32) { push(v, x) }`.

#### What the host sees

An exported or imported function is a wasm function whose parameters and results are the registers of its Encantis parameters and results, in order ([9.3](#93-wasm-type-mapping)):

- a number, `bool` or pointer is one value: `i32` for everything of 32 bits or fewer (`bool`, `u8`, `i16`, `u32`, `*T`, `[*]T`, `*[N]T`), `i64`, `f32` or `f64`; a `u128` is two `i64`s, the low half first, and wider integers one more `i64` for each 64 bits;
- a slice is two `i32`s, its address and its length;
- a struct or tuple is its fields, and a fixed array `[N]T` its N elements, each flattened in turn;
- an enum is an `i32` tag, then its slots, so an enum of unit variants is one `i32` ([Stack Representation](#stack-representation));
- several results are a wasm multi-value result.

Where a parameter is several wasm values, the WAT names each after its part: `points_ptr` and `points_len` for a slice, `to_x` for a field, `k_0` for an element. The `.wasm` file keeps no names; only the order counts. So `nearest` here is `(param i32 i32 f32 f32) (result i32 f32)` to the host, which passes the address and length of an array of points it wrote in the module's memory:

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

export memory

// The point of `points` nearest to `target`, and its squared distance
export func nearest(points: []Point, target: Point) -> (index: u32, dist: f32) {
  index = 0
  dist = 3.4e38
  for i, p in points {
    let dx = p.x - target.x
    let dy = p.y - target.y
    let d = dx * dx + dy * dy
    if d < dist {
      index = i
      dist = d
    }
  }
}

test "nearest" {
  let (index:, dist:) = nearest(&[(x: 0.0, y: 0.0), (x: 3.0, y: 4.0), (x: 1.0, y: 1.0)], (x: 3.0, y: 3.0))
  assert index == 1
  assert dist == 1.0
}
```

<!-- spec:end -->

A pointer or slice the host passes is checked where it comes in, once, before the body runs: a plain pointer is not 0, which is null ([2.5](#25-pointer-types)), and what it points at lies in memory, its end worked out in 64 bits, so it cannot wrap past 4 GiB. A `*T` is checked for its one value, a `*[N]T` for its N, and a `[]T` for its length's elements, which are also at most 4 GiB − 1 bytes; otherwise the call traps ([9.7](#97-traps)). So an index proven against a slice's length reads inside the slice. It is checked wherever it lies in the parameters, in a struct, a fixed array, or the payload of the variant an enum holds, and an imported function's result is checked the same way, on every call of it however the call is reached: directly, as a method call, or given for a comptime function parameter to a generic of another module. A none, a `?*T` or `?[]T` at address 0, is not checked; a many-pointer (`[*]T`) or a `*[!]T` has no extent to check, and is checked only for 0. A plain slice at address 0 is only the empty one, `(0, 0)`: given with a length, its first element would have the address of none, so `(0, 1)` for a `[]u8` traps; a `?[]T` at address 0 is none, whatever its length. Only what crosses from the host is checked: the function the wasm exports checks the parameters and then calls the exported function, so a call from inside the module, a recursive one, or a call of a library's export from another module of the program checks nothing:

<!-- spec:begin compile -->

```ents
memory 1

export func last(xs: []u64) -> u64 => xs[xs.len - 1] ?? 0

test "a slice that lies in memory" {
  assert last(&[1, 2, 3]) == 3
}
```

<!-- spec:end -->

Called from JavaScript, `last(0, 0x2000)` takes the whole 64 KiB memory, and `last(8, 0x2000)` traps at entry: its last element would lie past the end. Without the check, `last(0, 0x20000001)` would read `xs[0x20000000]` at address 2³² + 0, which is 0 in 32 bits.

The host is trusted to pass values of the declared types otherwise, unless the module is built with `--check-host` (below). Nothing else is checked or masked where a value comes in: a `u8` parameter given 300 is 300 in the function. An enum's tag is not checked either: given a tag no variant has, an `if let` chain with no `else` that names every variant traps, and an enum of two variants takes it for its second ([Variant Patterns](#variant-patterns)), and stored in memory the tag is truncated to its width ([Memory Representation](#memory-representation)). An exported function that takes a many-pointer (`[*]T`) is warned of, `exported function parameter 'p' uses [*] many-pointer — consider []u8 slice for a safe API`: the host can pass any address and no length, where a slice carries its length:

<!-- spec:begin compile -->

```ents
export memory

export func sum_at(p: [*]u32, n: u32) -> (total: u32) {
  total = 0
  for i in n { total += p[i] }
}
export func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}

test "both give the sum" {
  assert sum_at(&[1, 2, 3], 3) == 6 && sum(&[1, 2, 3]) == 6
}
```

```warnings
exported function parameter 'p' uses [*] many-pointer — consider []u32 slice for a safe API
```

<!-- spec:end -->

**A range at the host's edge is a promise.** A ranged type anywhere in what crosses between the program and the host is part of the module's contract with the host ([Ranged Integers](#ranged-integers)): in a parameter, a result or a global, in a field of a struct, an element of a `[N]T` or a field of a variant's payload, and in the memory a pointer, slice or many-pointer there points to. One rule says who keeps each: a range in a register is kept by the side that gives it, and a range in memory, behind a pointer, by both, since either side may write that memory at any time, whichever gave the pointer and whatever its `mut`. So the host keeps the ranges in an export's parameters, a host import's results, an imported global and what it writes in an exported global. The compiler trusts every range, the host's and those in memory alike, and emits no check (but where `--check-host` asks it to, below): `cell` below indexes its table with no bounds check, and a `u32#256` becomes a `u8` with no mask. A host that breaks the promise, passing 7 for a `u32#6`, gets unspecified results: the function may compute wrong values, read or write other data in the module's memory, or trap where an access falls past the end of that memory. A memory that the module exports is the host's to share, and whatever else the host lets use it sees what was written there. Nothing outside that memory is touched, since every load and store is a wasm access that the engine bounds, as are the `guard` and `bounds` checks of a C library from `encantis lib`; a library built with `--checks none` checks no access, and loses that last guarantee too ([Tools](#tools)). The program keeps the ranges in an export's results, an import's parameters and what it writes in a global, only as long as the host has kept its own: `export func f(i: u32#6) -> u32#6 => i` returns 7 when it is given 7. An exported global, which both sides write, and memory are in range while neither side writes a value out of range. Each range is written where the host reads the interface, with the side that keeps it: beside the export or import in the WAT, `(export "cell" (func $cell)) ;; the host keeps i: u32#6 (0..5)` (`the program keeps result: ...` for a result, `the host and the program keep` for an exported global and for memory, `p.*: u32#6`), in the types `encantis meta` gives (hover and signature help show them too), and in the README and FFI header `encantis lib` writes, which say where each one crosses: an argument, a result, a global, or the memory at an argument.

<!-- spec:begin compile -->

```ents
data table = [2:u8, 3, 5, 7, 11, 13]

// The host passes i from 0 to 5: a promise the function trusts, with no check
export func cell(i: u32#6) -> u8 => table[i]

// A host that can't promise it passes a u32, and the function narrows it
export func cell_or_0(i: u32) -> u8 => if i < table.len { table[i] } else { 0 }

// The host may write an exported global too: both keep it from 0 to 3
export global level: u32#4 = 0

test "a ranged parameter is a promise the caller keeps" {
  assert cell(5) == 13
  assert cell_or_0(5) == 13
  assert cell_or_0(6) == 0
}
```

<!-- spec:end -->

**`--check-host` checks the values too.** A module built with `--check-host` ([Tools](#tools)) does not trust the host for the values it gives: where a pointer or slice is checked, an exported function's parameter and an imported function's result, each value is also checked to be of its type, and the call traps where one is not ([9.7](#97-traps)). A `u8` or a `u16` is at most 255 or 65535; an `i8` or an `i16` is its own sign extension, which `i32.extend8_s` or `i32.extend16_s` gives back; a `bool` is 0 or 1; a ranged integer `T#N` is below N, compared unsigned, a `u64#N` in its `i64` and a `u128#N` or wider word by word from the most significant, the words that must be 0 OR-ed and compared once; and an enum's tag is one its variants have, then the payload of the variant it holds is checked as any value is (an enum of one variant's with no compare of its tag, which is 0 once checked). A value is checked wherever it lies in the parameters or results, in a struct, a tuple, a fixed array or a payload, at any depth. Each is one compare and a trap (a `u32#1`, whose one value is 0, is its own test: `(if (local.get 0) (then (unreachable)))`; a ranged `u128` or wider takes more: one compare for the words that must be 0, OR-ed, and up to two for each other word (none for a low word that may be anything), so `u512#5` is two, `(i64.ne (i64.or w7 … w1) 0)` and `(i64.gt_u w0 4)`, and `u128#((1 << 64) + 3)` three), in the `%entry` function that checks pointers, or in the function around an import, so a call from inside the module still checks nothing. Every other type takes every bit pattern of its registers (`u32`, `i32`, `u64`, `i64`, a `u128` and wider with no range, `f32`, `f64`), and adds nothing. An optional is a `?*T` or a `?[]T`, whose none is a valid address, so it adds nothing either; its pointer or slice is checked as it always is. A function with nothing to check is exported as it is. An imported global is not checked, a pointer in one included ([7.1](#host-imports)), and neither is what the host writes in an exported global or in memory. The ranges the WAT notes beside an export or an import are still the host's to keep: the flag makes a broken one trap where it comes in, in place of giving unspecified results. Without the flag nothing of this is emitted, and the module is the same, byte for byte.

Built with `--check-host`, `by_byte(300)`, `by_range(7)` and `step(3, 0)` trap at entry, and `picked()` traps when `pick` gives 6; built without it, the first two read past `table` and `six`, and the last reads past `six` too:

<!-- spec:begin compile -->

```ents check-host
data table = mut [0:u32; 256]
data six = [1:u32, 2, 3, 4, 5, 6]

enum Op { Push(v: u8), Pop, Jump(at: u32#6) }

import "env" "pick" func pick() -> u32#6

export func by_byte(b: u8) -> u32 => table[b]
export func by_range(i: u32#6) -> u32 => six[i]
export func step(op: Op) -> u32 {
  if let Jump(at:) = op { return six[at] }
  return 0
}
export func picked() -> u32 => six[pick()]

test "a call from inside checks nothing" {
  assert by_range(5) == 6
  assert step(Jump(2)) == 3
}
```

```wat
(import "env" "pick" (func $pick%host (result i32)))
(func $pick (result i32) (local i32)
  (if (i32.gt_u (local.tee 0 (call $pick%host)) (i32.const 5)) (then (unreachable)))
  (local.get 0))
(func $by_byte%entry (param i32) (result i32)
  (if (i32.gt_u (local.get 0) (i32.const 255)) (then (unreachable)))
  (call $by_byte (local.get 0)))
(func $step%entry (param i32) (param i32) (result i32)
  (if (i32.ge_u (local.get 0) (i32.const 3)) (then (unreachable)))
  (if (i32.eq (local.get 0) (i32.const 0))
    (then (if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))))
  (if (i32.eq (local.get 0) (i32.const 2))
    (then (if (i32.gt_u (local.get 1) (i32.const 5)) (then (unreachable)))))
  (call $step (local.get 0) (local.get 1)))
(export "by_byte" (func $by_byte%entry))
(export "by_range" (func $by_range%entry))
(export "picked" (func $picked))
```

<!-- spec:end -->

An exported global is a mutable wasm global, which the host can read and write; one of several values is one wasm global per value, named `name_part` as a parameter is (`size_w`, `order_ptr` and `order_len` for a slice, `pos_0` and `pos_1` for a tuple exported as `"pos"`, `g_tag`, `g_0`, ... for an enum). A part's name is an export name like any other: `export global size: (w: u32, h: u32)` beside an `export func size_w()` is `export name 'size_w' is used twice`, as above. A global imported from the host is an immutable wasm global.

#### Starting and running

A module has no code that runs when it starts: a global starts with its constant value, and the data is in the memory as the module is instantiated. No other code runs but the functions the host calls.

A command-line program that a WASI host runs, as `encantis run file.ents` does, exports its entry point as `_start` and its memory as `memory`, and imports only from `wasi_snapshot_preview1` (as `lib/io.ents` does):

<!-- spec:begin compile -->

```ents
import "wasi_snapshot_preview1" "fd_write" func fd_write(fd: i32, iovs: [][]u8, written: *mut u32) -> i32

export memory

data written = mut 0:u32

export "_start" func main() {
  fd_write(1, &["Hello, world!\n"], written)
}
```

<!-- spec:end -->

`encantis run` gives the module no import but WASI's: one from any other module stops it before it starts. It runs `_start` and needs the memory exported under the name `memory`.

### 7.3 Memory Declarations

A program has at most one linear memory, measured in pages of 64 KiB (65536 bytes). It has one when it uses memory: when it has data (a `data` declaration, or a literal laid out in memory), when a pointer or slice is anywhere in it (a parameter, a local, a global), when its code loads or stores (through a pointer cast from an integer, `(p as *u32).*`, or one a pattern binds, `Darker(c: inner) => inner.*`), or when a module declares the memory. A program that uses none has no memory.

A memory declaration, `memory`, then optionally its size in pages, chooses the memory's size; `export` before it also gives it to the host:

| Declaration | Pages at the start | Exported as |
|---|---|---|
| `memory` | what the data needs | not exported |
| `memory 8` | 8 pages | not exported |
| `export memory` | what the data needs | `"memory"` |
| `export memory 8` | 8 pages | `"memory"` |
| `export "mem" memory 8` | 8 pages | `"mem"` |

- The size is the minimum, the number of pages the module has when it starts. Without one written, it is what the data needs: `max(1, ceil(end / 65536))`, where `end` is the address just past the last byte of data, which starts at address 8 ([9.0](#90-data-layout)).
- No maximum is written in the module: how far the memory may grow is the engine's own limit.
- A program that uses memory and declares none gets that memory with the minimum the data needs and no export. The declaration is needed only to choose the size or to export the memory.
- The size is an integer literal, in any base: `memory 0x10` is 16 pages. A name, even a `def`'s, an expression, or a number with a type (`memory pages`, `memory 1 + 1`, `memory 2:u32`) is a syntax error, and so is a second number. It must be from 0 to 65536 (65536 pages are 4 GiB), else an error at the declaration (`memory size -1 is negative: a size is a number of pages`, `memory size 70000 is more than 65536 pages, the 4 GiB a 32-bit memory addresses`). The size is at least what the data needs, which is known once the data is laid out: where the program is built (`encantis compile`, `test`, `wasm`), not by `encantis check`, a smaller one is `memory minimum 1 is too small for the data: it ends at 70008 bytes, which needs 2 pages`, at the declaration. Leave the minimum out unless the program needs more than its data. Address 0 is null, and the null page is in page 0: a program in which any value is a pointer or a slice, or holds one, in any module, has at least 1 page of memory, and `memory 0` is refused there (`pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1``). A type alone makes no value: an imported function that nothing calls can take a `*u8`. A value in a `test` block counts only where the tests are built: `encantis check` and `encantis test` refuse a `memory 0` for it, and `encantis wasm` does not.
- A program has one memory declaration at most, in any one of its modules. Where it is, its sizes and its export are the program's memory's, also in a module that another imports. A second one is an error where it is written, and the error says where the first is: `memory is already declared: a program has one memory declaration at most (first declared at 1:1)` in the same module, `(first declared at lib.ents:1:1)` in another, named by its path from the directory of the file the program is built from, `(first declared at x/lib.ents:1:1)`, where another module of the program has a file of that name. Of two modules, the one checked later has the error: a module is checked after the modules it imports, and those in the order its imports are written, so with `main.ents` importing `lib.ents` it is `main.ents`'s, and with `main.ents` importing `a.ents` and then `b.ents`, it is `b.ents`'s. A module that only a `test` block imports is part of the program only where the tests are built ([12.4](#124-declarations-in-a-test)): `encantis check` and `encantis test` report a memory declared there as well, and `encantis wasm` does not.

The host sees the memory only when it is exported. Exporting it is what lets a host read a string a function returns or write an array it passes in, and WASI needs it under the name `memory` ([Starting and running](#starting-and-running)).

<!-- spec:begin compile -->

```ents
// No size written: the minimum is what the data needs, 100008 bytes in 2 pages
export memory

data buf = mut [0:u8; 100000]

// Fills the buffer, and returns its last byte
export func fill(v: u8) -> u8 {
  buf[..] = v
  return buf[buf.len - 1]
}

test "the memory holds the data" {
  assert fill(7) == 7
}
```

```ents
// No pointer in a parameter or a local: the loads alone give it a memory
enum Shade { Plain, At(c: *u8) }

export func shade(s: Shade) -> u8 => if let At(c: inner) = s { inner.* } else { 0 }

export func peek(p: u32) -> u32 => (p as *u32).*

test "the loads read memory" {
  assert shade(Plain) == 0
  assert peek(8) == 0
}
```

```ents
memory 1
export memory 2

export func one() -> u32 => 1
```

```errors
memory is already declared: a program has one memory declaration at most (first declared at 1:1)
```

```ents
export memory 70000
```

```errors
memory size 70000 is more than 65536 pages, the 4 GiB a 32-bit memory addresses
```

```ents
export memory 0

export func size(s: []u8) -> u32 => s.len
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory -1
```

```errors
memory size -1 is negative: a size is a number of pages
```

```ents
memory -0x1
```

```errors
memory size -1 is negative: a size is a number of pages
```

```ents
memory -0b1
```

```errors
memory size -1 is negative: a size is a number of pages
```

<!-- spec:end -->

The memory does not grow while the program runs, unless the host grows an exported one: `memory-size` and `memory-grow` are not implemented ([10.3](#103-memory-builtins)). Nothing in it is allocated but the data: the rest, from the end of the data up, is the program's to use as it likes ([`lib/stack.ents`](../lib/stack.ents) is one way).

---

## 8. Generics

A generic function is written once and compiled once for each type it is used with. Types are passed as compile-time parameters; nothing of them exists at run time. A generic type ([8.5](#85-generic-types)) is a type with type parameters, a comptime function parameter ([8.6](#86-comptime-function-parameters)) is how a generic is given a function to call, and a comptime value parameter ([8.7](#87-comptime-value-parameters)) is how it is given a number, such as the length of an array, `[n]T`. Method-call syntax, `v.push(7)` ([4.9](#49-method-call-syntax)), is what makes generic code read well, also where a call passes the functions a generic is given: `seen.add(c, hash_cell, eq_cell)` ([8.6](#86-comptime-function-parameters)).

Every example of this chapter is compiled and its tests run, as the reference's examples are; the programs under [`examples/generics/`](../examples/generics) carry more tests of the same functions.

<!-- spec:begin compile -->

### 8.1 Compile-Time Parameters

A parameter marked `comptime` is given at compile time. The function is compiled once for each distinct set of compile-time arguments it is called with, and each copy is an ordinary function that has only the remaining parameters.

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

export func widest(a: u32, b: u32) -> u32 => larger(u32, a, b)
export func longest(a: f64, b: f64) -> f64 => larger(a, b)
```

compiles to exactly the module this does:

```ents same-wasm
func larger_f64(a: f64, b: f64) -> f64 => if a > b { a } else { b }
func larger_u32(a: u32, b: u32) -> u32 => if a > b { a } else { b }

export func widest(a: u32, b: u32) -> u32 => larger_u32(a, b)
export func longest(a: f64, b: f64) -> f64 => larger_f64(a, b)
```

A **type parameter** is written `comptime T: type`. Its name starts with an upper-case letter, like every type name. Inside the function `T` is a type: it can be used wherever a type can be written (`x: T`, `[]T`, `*mut T`, `sizeof(T)`, `p as [*]mut T`) and passed on as a type argument (`fact(T, n - 1)`). A comptime parameter may also be a function ([8.6](#86-comptime-function-parameters)) or a number, `comptime n: u32` ([8.7](#87-comptime-value-parameters)). `type` is written in two places only: as the type of a comptime parameter, and as the result of a generic type ([8.5](#85-generic-types)). A type is not a value: `let t: type = u32` is a syntax error. A type parameter need not be used: `func tick(comptime T: type) -> u32` is called `tick(u32)`, each type given is an instance of its own ([8.4](#84-instances)), and with nothing to infer it from such a function has only the explicit form (`cannot infer T for 'tick'`).

Rules:

1. Comptime parameters may appear anywhere in the parameter list; by convention they come first, in the order a type writes them: a value parameter `n` before a type parameter `T`, as in `[n]T`. A parameter's type may mention any comptime parameter of the same function.
2. `comptime` is only written in the parameter list of a named function declared with `func` at module level, and in the signature a source import may write for such a function ([7.1](#71-imports)). Every parameter of such a function has a name.
3. A function with a comptime parameter is a *generic function*. It is not a value: it cannot be stored, passed as an argument, or exported to the host (`generic function 'larger' must be called`). It can only be called. Its name is unique in its module.
4. A type parameter's name is its own: it is not the name of a type the module declares, before or after the function, and no two parameters of the function share a name.
5. A generic function is checked where it is declared, whether or not anything calls it, and once: its parameter list by the rules above, what a comptime parameter may be (a type, an integer type or a function type, [8.9](#89-not-implemented)), the case of each comptime parameter's name ([8.6](#86-comptime-function-parameters), [8.7](#87-comptime-value-parameters)), that no parameter has a def's name ([3.4](#34-functions)), and its signature and body for every type its type parameters could be given, by what their classes allow ([8.3](#83-requirements)). One that is never called is checked all the same, and nothing is emitted for it. An instance checks only what depends on the numbers it is given: ranges, lengths and comptime arithmetic ([Errors in an instance](#errors-in-an-instance)).

`comptime` is a reserved word.

Three ways of writing a parameter that are near misses are refused with the fix, and so are the other breaches of these rules:

```ents
type Pt = (q: i32, r: i32)

func a(comptime t: type, x: u32) -> u32 => x
func b(T: type, x: u32) -> u32 => x
func c(comptime N: u32, p: *[N]u8) -> u8 => p[0]
func d(comptime Pt: type, x: Pt) -> Pt => x
func e(comptime T: type, comptime T: type, x: T) -> T => x
func f(comptime T: type, u32) -> u32 => 0
func g(comptime on: bool, x: Nope) -> u32 => 0     // never called: Nope is not looked at
```

```errors
a type parameter's name starts with an upper-case letter: write 'comptime T: type'
a parameter of type 'type' must be comptime: write 'comptime T: type'
a value parameter's name starts with a lower-case letter: write 'comptime n: u32'
type parameter 'Pt' has the name of a type declared in this module
type parameter 'T' is declared twice
a generic function's parameters need names
comptime parameter 'on' is bool: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
```

### 8.2 Calling a Generic Function

A call to a generic function is written in one of two forms.

**Explicit.** Every parameter gets an argument, in order. The argument of a type parameter is a type, written as it is after a colon:

```ents
type Pt = (q: i32, r: i32)

func pick(comptime T: type, first: bool, a: T, b: T) -> T => if first { a } else { b }
func head(comptime T: type, xs: []T) -> T {
  assert xs.len > 0
  return xs[0]
}

export func a(c: bool, x: u8, y: u32) -> u32 => pick(u32, c, x, y)      // x is widened, as for any u32 parameter
export func b(c: bool, p: Pt, q: Pt) -> Pt => pick(Pt, c, p, q)
export func c(c: bool, p: (i32, i32), q: (i32, i32)) -> (i32, i32) => pick((i32, i32), c, p, q)
export func d(xs: [][]u8) -> []u8 => head([]u8, xs)
export func e(xs: []*mut Pt) -> *mut Pt => head(*mut Pt, xs)
export func f(xs: []u64) -> u64 => head(u64, xs)
export func g(c: bool, n: []u8, p: Pt) -> []u8 => pick((name: []u8, at: Pt), c, (name: n, at: p), (name: "-", at: p)).name
```

In that position a name is read as a type even if a variable of the same name is in scope (`u8` there is the type, as it is in `let x: u8`). A ranged type is a type argument like any other, and the instance keeps it: with `keep(comptime T: type, x: T) -> T`, `keep(u32#8, k & 7)` is a `u32#8`, which indexes a `*[8]u32` with no check, as does the inferred `keep(k & 7)`. In the instance the parameter is a name for that type, as `type T = …` above the function written by hand would be, whatever name a call gave it: `let r = d` of a `d: T` is a `T`, with its ranges, where `T` is a struct, a tuple or a fixed array ([Ranged Integers](#ranged-integers)), and of the plain type where it is a number (`let r: T = d` keeps the range).

**Inferred.** All type parameters are left out, and the compiler finds them from the other arguments:

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func head(comptime T: type, xs: []T) -> T {
  assert xs.len > 0
  return xs[0]
}
func swap(comptime T: type, a: *mut T, b: *mut T) {
  let tmp = a.*
  a.* = b.*
  b.* = tmp
}

data primes = [2:u16, 3, 5, 7]

export func a(x: u32, y: u32) -> u32 => larger(x, y)       // T = u32
export func b(x: f64) -> f64 => larger(x, 0.5)              // T = f64; the literal is an f64
export func c(x: u64) -> u64 => larger(1, x)                // T = u64, decided by x
export func d(xs: []u64) -> u64 => head(xs)                 // T = u64, from []T
export func e() -> u16 => head(primes)                      // T = u16: a data array is a slice here
export func f(p: *mut i64, q: *mut i64) { swap(p, q) }      // T = i64, from *mut T

test "inferred calls" {
  assert a(3, 7) == 7
  assert b(0.25) == 0.5
  assert c(0) == 1
  assert e() == 2
}
```

**Which form a call is** depends only on how many arguments it has. If a function has `P` parameters of which `K` are type or value parameters, a call with `P` arguments is explicit and a call with `P - K` arguments is inferred. A comptime function parameter is not one of the `K`: its argument is written in both forms ([8.6](#86-comptime-function-parameters)). `apply(comptime T: type, x: T, comptime f: (T) -> T)` is called `apply(7:u32, inc)` or `apply(u32, 7, inc)`. Anything else is an error that says both counts: `apply(7:u32)` is `'apply' expects 2 arguments, or 3 with its type argument written; got 1`. There is no form that writes some comptime arguments and infers others. Arguments are positional. A value parameter is inferred from the length of an array in an argument's type ([8.7](#87-comptime-value-parameters)).

#### How type parameters are inferred

1. **The arguments given for a type parameter decide it together.** They agree as in [3.3](#33-variables). A `u8` and a `u32` decide `u32`, while a `u8` and an `i8` require a cast. A fresh literal such as `&[2]` given for `[]T` contributes its element type to agreement, also inside a tuple or an array, at the end of a branch too: with `p: (T, T)`, `g(if c { (&1, &(2:i64)) } else { (&3, &(4:i64)) })` has `T = *i64`. Memory that already exists fixes `T` exactly. With `has(comptime T: eq, xs: []T, x: T)`, `has(bytes, n)` for a `[]u8` and a `u32` `n` is `has(u8, ...)`, and `n` is refused (`argument 2: cannot assign u32 to u8`), while a `[]u64` and a `u8` make `T = u64`. A call's own result is never used: `larger(a, b)` with two `u8`s returned as a `u32` is `larger(u8, a, b)`, widened where it is returned.
2. **Deciding is matching shapes.** The parameter's written type is laid over the argument's type: `T` against `u32` gives `T = u32`; `[]T` against `[]u64` gives `T = u64`; `*mut T` against `*mut i64` gives `T = i64`; `(T, U)` against `(i32, f64)` gives both. Matching looks through the conversions an argument gets anyway, and through nothing else:

   | Parameter | Argument | Result |
   |---|---|---|
   | `*T` | `*mut X` | `T = X` |
   | `[]T` | `[]mut X` | `T = X` |
   | `[]T`, `[*]T`, `?[]T` | `*[N]X` or `*mut [N]X` (a `data` array, `mut` or not; a string) | `T = X` |
   | `[]mut T`, `[*]mut T` | `*mut [N]X` (a `mut` data array) | `T = X` |
   | `?*T` | `*X` or `*mut X` | `T = X` |
   | `?[]T` | `[]X` or `[]mut X` | `T = X` |
   | `*T` | `[*]X` | no match: what a many-pointer points to is not a type by itself. `[*]T` matches it |
   | `T` | a value known to lie in a range, `u32#12` | `T = u32`, including when the value supplies a tuple field |
   | `T` | a struct or tuple value, `e` with `e: (a: u8#2, b: u32)` | `T` is its type exactly, ranges included: a struct value is never converted, so `size(e)` is `size((a: u8#2, b: u32), e)` |
   | `T` | `u8`, where another argument for `T` is `u32` | `T = u32` |
   | `*Vec(T)` | a pointer to a struct of `Vec`'s shape | `T` from the field that is made of it ([8.5](#85-generic-types)) |
   | `(T) -> T` | a function, `inc` | `T` from its parameter, or else its result |
   | `(T, T)` | a tuple with a literal in it, `(i, 1)` with `i: u32` | `T = u32`, from its typed part |
   | `T`, `?*T`, `?[]T` | `none` | nothing: the other arguments decide `T`, and `none` is checked against the parameter's type then |

   Type aliases are transparent, as everywhere.
3. **Literal arguments take the type they meet.** With `a: u8`, `larger(a, 1000)` is an error. Write `larger(a as u16, 1000)`. For arguments given directly for `T`, the types agree as in [3.3](#33-variables), field by field for tuples and element by element for array literals. The remaining literal types take their defaults. Thus `larger(1, 2)` uses `i32` and `larger(1.0, 2.5)` uses `f64`. For `p: (T, T)`, both fields join the other arguments for `T`. Thus `keep((i, 1))` for `i: u32` gives `T = u32`, and `keep((1, 2))` gives `T = i32`. With `xs: []T, alt: T`, an array literal for `xs` can take the element type determined by `alt`. An empty array has no element to decide `T`. For `[]` given for `[0]T` or `&[]` given for `[]T`, another argument must decide `T` or the caller must write it.
4. **Every other argument is an ordinary argument.** Once `T` is decided, the remaining arguments are checked against the parameter types with `T` filled in, exactly as for a hand-written function: the same implicit conversions, the same errors.
5. **Nothing is taken from where the call goes.** If no argument is given for a type parameter the call is an error and the type has to be written: a type parameter that appears only in the result (`zero()`) is not decided by the type the call is given to. An argument that has an error of its own decides nothing either, and the call adds no error to it.
6. **`()` is never a type argument.** It has no values, so there is nothing to pass for a parameter of that type. An argument without a value, such as a call of a function that returns nothing, is an error where it stands: `argument 1 of 'id' has no value`.

```ents
func pick(comptime T: type, x: T, y: T) -> T => x
func pair() -> (i32, i32) => pick((1, 2), (3, 4))
func mixed(a: u8, b: u16) -> (u16, u8) => pick((b, 1), (a, a))
func keep(comptime T: type, x: T, v: (T, T)) -> T => x
func fields(a: u8, b: u16) -> u16 => keep(b, (a, b))
```

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: i32, b: u64) -> u64 => larger(a, b)
```

```errors
cannot infer T for 'larger': its arguments are i32 and u64 (write a cast, as in x as T)
```

Write the type argument, `larger(u64, a as u64, b)`, or cast an argument.

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func zero(comptime T: int) -> T => 0

func f() -> i32 => larger(1, 2)                   // T = i32: the constants' default
func g() -> u32 => zero()
```

```errors
cannot infer T for 'zero': write the type argument, as in zero(u32)
```

For a function with other parameters, the hint shows them: `cannot infer T for 'tag': write the type argument, as in tag(u32, ...)`.

The arguments for one type parameter agree before the value reaches its destination.

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, a: T) -> T => a + a

func mixed(a: u8, b: u32) -> u32 => larger(a, b)     // larger(u32, a, b)
func signed(a: u8, b: i8) -> i16 => larger(b as i16, a)     // larger(i16, b, a)
func real(a: u8, y: f32) -> f32 => larger(a to f32, y)   // larger(f32, a to f32, y)
func wraps(a: u8) -> u32 => twice(a)                 // twice(u8, a), widened where it is returned
func wide(a: u8) -> u32 => twice(u32, a)
func method(a: u8) -> u32 => a.twice()               // a method call is the same call: twice(u8, a)

test "the arguments for a type parameter agree" {
  assert mixed(200, 100000) == 100000
  assert signed(200, -1) == 200
  assert real(3, 2.5) == 3.0
  assert wraps(200) == 144
  assert wide(200) == 400
  assert method(200) == 144
}
```

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func has(comptime T: eq, xs: []T, x: T) -> bool => xs.len > 0

func f(xs: []u8, n: u32) -> bool => has(xs, n)       // T = u8, from []T
func g(a: u8) -> u8 => larger(a, 1000)
func h() -> u8 => larger(1, 2)                       // larger(i32, 1, 2)
```

```errors
argument 2: cannot assign u32 to u8
argument 2: cannot assign int(1000) to u8
cannot assign i32 to u8
```

### 8.3 Requirements

A generic is checked once, where it is declared, for every type it could be given. Inside its body a type parameter is a type of its own, opaque: a value of it can be held, passed, returned, stored in memory and loaded (`*T`, `[]T`, `[*]mut T`, `sizeof(T)`), and given to a function that takes a `T`, and nothing else is known of it. It has no fields, no constructor and no none (`?T` is refused: write `?*T` or `?[]T`), it converts to no other type and no other type to it, and no operator applies to it, unless its declaration says so with a **class**:

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, x: T) -> T => x + x
func low(comptime T: int, x: T) -> T => x & 0x7f
func length(comptime T: float, x: T, y: T) -> T => sqrt(x * x + y * y)
func same(comptime T: eq, a: T, b: T) -> bool => a == b

export func f(a: u32, b: u32) -> u32 => larger(a, b) + twice(a) + low(b)
export func g(x: f64, y: f64) -> f64 => length(x, y)
export func h(p: *u8, q: *u8) -> bool => same(p, q)
```

| Class | What the body may do with a `T` | The types that are of it |
|---|---|---|
| `eq` | `==` and `!=` | every number type (ranged and wide integers too), `bool`, every pointer (`*T`, `[*]T`, `?*T`, `*[N]T`, ...), every slice and optional slice, an enum whose variants are all unit variants |
| `ord` | what `eq` does, and `<`, `<=`, `>`, `>=` | every number type (ranged and wide integers too), and the many-pointers `[*]T` |
| `int` | comparisons and arithmetic, plus `%`, `&`, `\|`, `^`, `~`, shifts and rotations | `i8` to `i64`, `u8` to `u64` |
| `float` | comparisons and arithmetic, plus `sqrt`, `ceil`, `floor`, `trunc`, `nearest`, `copysign` | `f32` and `f64` |

Both `int` and `float` include `ord`, which includes `eq`. Both arithmetic classes give `+`, `-`, `*`, `/`, unary `-`, `min`, `max`, `abs`, [constants](#constants-in-a-generic) and casts to and from numbers.

A type parameter names one class, as in `comptime T: int`, or none, as in `comptime T: type`. Class names are ordinary identifiers elsewhere. Joining classes with `+` is an error. For `comptime T: int + ord` the compiler suggests `comptime T: int`, since `int` includes `ord`. No type is both `int` and `float`, so `int + float` is impossible, as is calling `sqrt(x)` with `x: T` for `T: int`.

Each class promises only operations defined for every type in it. The `int` class excludes ranged integers because arithmetic on a `u32#8` gives a `u32`, and wide integers because `u128` and wider types lack `/` ([2.2](#22-primitive-types)). `int` also gives the bit counts `clz`, `ctz` and `popcnt`, as every type in it is at most 64 bits.

A binary operator takes two values of the same type parameter, or one and a constant, and gives a `T` (a `bool` for a comparison). A `T` and a `u32` are two types, as `u8` and `u32` are, and meet nowhere: convert explicitly. A shift has its value's type, as any shift does ([4.2](#42-bitwise-operators)): a `T` shifted by a count of any integer type, `x << n` with `n` a `u32` or another type parameter of `int`, is a `T`, and so is `x <<= n`. A literal count must be below the width of every type of the class, so below 8 for an `int`. A count cast to `T` is concrete.

```ents
func larger(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }
func neg(comptime T: ord, a: T) -> T => -a
func add(comptime T: float, a: T, b: T) -> T {
  let sum = a
  sum += b
  return sum % 2
}
func mixed(comptime T: int, a: T, n: u32) -> T => a + n
func field(comptime T: type, p: T) -> i32 => p.q
func maybe(comptime T: type, x: ?T) -> u32 => 0
```

```errors
'>' needs T to be ord: declare comptime T: ord
'-' needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
'%' needs T to be int, and T is float: no type is both float and int
'+' cannot be applied to T and u32: a value of the type parameter T meets one of T or a constant
no field 'q' on type T
cannot make T optional: only a pointer or a slice has a none
```

A [conversion](#explicit-casts) in a generic must be valid for every type the class admits, and its error names a type of the class it fails for and a fix for every one: `x to ?*u8` with `T: int` is `… none is written none, and an address is made a plain pointer, x to *u8`, `x as bool` is `cannot cast T to bool: compare it instead (x != 0)` (`0.0` for `float`), and a function type's value converts to and from a `T` of `int` as it does to and from each integer (`f as T`). Each instance of `x to T` uses just the instructions its type pair needs. With `x: u64` and `T: int`, the `u32` instance wraps and the `u64` instance needs no instruction. Writing `x as T` promises that every instance is free of such a wrap. The width and kind requirements of `asbits` and `within` also apply to every instance.

```ents
func low(comptime T: int, x: u64) -> T => x to T
func real(comptime T: float, x: f64) -> T => x to T

test "one conversion for every type in the class" {
  assert low(u32, 0x100000001) == 1
  assert low(u64, 0x100000001) == 0x100000001
  assert real(f32, 16777217.0) == 16777216.0
  assert real(f64, 16777217.0) == 16777217.0
}
```

```ents
func low(comptime T: int, x: u64) -> T => x as T
func real(comptime T: float, x: f64) -> T => x as T
```

```errors
cannot cast u64 to T where T is i8: write x to T
cannot cast f64 to T where T is f32: write x to T
```

```ents
type F = (u32) -> u32

func index(comptime T: int, f: F) -> T => f as T
func test_of(comptime T: int, x: T) -> bool => x as bool
func address(comptime T: int, x: T) -> ?*u8 => x to ?*u8
func scale(comptime T: float, p: *u8) -> T => p to T
func real(f: F) -> f32 => f to f32
```

```errors
cannot cast T to bool: compare it instead (x != 0)
cannot cast T to ?*u8 where T is i8: none is written none, and an address is made a plain pointer, x to *u8
cannot cast *u8 to T where T is f32: an address is no float — cast through u32, (p as u32) to T
cannot cast F to f32: a function type's value is no float — cast through u32, (f as u32) to f32
```

```ents
func key(comptime W: int, w: W) -> u32 => (w to u32) * 0x9e3779b1
func scaled(comptime T: int, x: T, k: f64) -> T => ((x to f64) * k) to T

export func f(a: u8, b: i64) -> u32 => key(a) ^ key(b)
export func g(x: i32) -> i32 => scaled(x, 1.5)

test "casts in each instance" {
  assert f(1, 0) == 0x9e3779b1
  assert g(4) == 6
}
```

#### Constants in a generic

In a generic, a constant used as a `T` must be a value of every type `T` may be. For `T: int`, that means integer literals from 0 through 127. For `T: float`, it means float literals in range for `f32`.

```ents
func zero(comptime T: int) -> T => 0
func half(comptime T: float, x: T) -> T => x * 0.5
```

These constants fail the check at the declaration.

```ents
func f(comptime T: int, x: T) -> T => x + 300
func g(comptime T: int, x: T) -> T => x - (-1)
func h(comptime T: int, x: T) -> T => x * 0.5
func k(comptime T: eq, x: T) -> bool => x == 0
func zero(comptime T: type) -> T => 0
```

```errors
300 is not a value of every type T: int may be, such as i8
-1 is not a value of every type T: int may be, such as u8
0.5 is not a value of every type T: int may be, such as i8
0 is not a value of the type parameter T: eq, which may be no number: declare comptime T: int
0 is not a value of the type parameter T, which may be no number: declare comptime T: int
```

The [exactness rule for literal operations](#33-variables) applies here too. For `T: float`, the result of `1.0 / 3.0` would have to be exact in both `f32` and `f64`.

```ents
func third(comptime T: float, x: T) -> T => x + (1.0 / 3.0)
```

```errors
not exactly representable
```

#### Calls in a generic

A call in the body is checked once too, with the types as they are there: a function that takes a `u32` does not take a `T`, whatever `T` turns out to be. Where each type a generic is used with needs a function of its own, such as a hash and an equality for a key, the generic takes them as comptime function parameters ([8.6](#86-comptime-function-parameters)), whose types name `T`:

```ents
func hash_u32(k: u32) -> u32 => k * 0x45d9f3b
func hash_bytes(k: []u8) -> (h: u32) {
  h = 0x811c9dc5
  for w in k {
    h = (h ^ w) * 0x01000193
  }
}
func eq_u32(a: u32, b: u32) -> bool => a == b
func eq_bytes(a: []u8, b: []u8) -> bool {
  return false when a.len != b.len
  let other = b[..a.len]
  for i, c in a {
    return false when c != other[i]
  }
  return true
}
func bucket(comptime K: type, k: K, n: u32, comptime hash: (K) -> u32) -> u32 => k.hash() % n
func same(comptime K: type, a: K, b: K, comptime hash: (K) -> u32, comptime eq: (K, K) -> bool) -> bool => hash(a) == hash(b) && a.eq(b)

export func f(a: []u8, b: []u8) -> u32 => if a.same(b, hash_bytes, eq_bytes) { a.bucket(16, hash_bytes) } else { bucket(7:u32, 3, hash_u32) }
export func g(a: u32, b: u32) -> bool => same(u32, a, b, hash_u32, eq_u32)
```

`same` given `hash_bytes` and `eq_bytes` calls them; given `hash_u32` and `eq_u32` it calls the other pair. All of them are direct calls, and the module is the one with every function written out under a name of its own:

```ents same-wasm
func hash_u32(k: u32) -> u32 => k * 0x45d9f3b
func hash_bytes(k: []u8) -> (h: u32) {
  h = 0x811c9dc5
  for w in k {
    h = (h ^ w) * 0x01000193
  }
}
func eq_u32(a: u32, b: u32) -> bool => a == b
func eq_bytes(a: []u8, b: []u8) -> bool {
  return false when a.len != b.len
  let other = b[..a.len]
  for i, c in a {
    return false when c != other[i]
  }
  return true
}
func bucket_bytes(k: []u8, n: u32) -> u32 => hash_bytes(k) % n
func bucket_u32(k: u32, n: u32) -> u32 => hash_u32(k) % n
func same_bytes(a: []u8, b: []u8) -> bool => hash_bytes(a) == hash_bytes(b) && eq_bytes(a, b)
func same_u32(a: u32, b: u32) -> bool => hash_u32(a) == hash_u32(b) && eq_u32(a, b)

export func f(a: []u8, b: []u8) -> u32 => if same_bytes(a, b) { bucket_bytes(a, 16) } else { bucket_u32(7:u32, 3) }
export func g(a: u32, b: u32) -> bool => same_u32(a, b)
```

A call of a function that does not take a `T`, in either form, is refused where it is written, once in each body however many calls ask for it, and so is a name nothing declares. In method form, where the type has no such member and no function of the name exists, the message names both, as anywhere ([4.9](#49-method-call-syntax)):

```ents
func hash(k: u32) -> u32 => k * 0x45d9f3b
func same(comptime K: type, a: K, b: K) -> bool => hash(a) == hash(b) && eq(a, b)
func label(comptime K: type, k: K) -> u32 => k.hash()
func pick(comptime K: type, k: K) -> u32 => k.nothing()
```

```errors
no function 'hash' accepts (K)
unknown identifier 'eq'
no function 'hash' accepts (K)
no field 'nothing' on type K, and no function 'nothing' accepts (K)
```

A call of another generic passes the classes on: the type it is given must be of the class the callee declares, a type parameter by its own:

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func largest(comptime T: eq, a: T, b: T, c: T) -> T => larger(larger(a, b), c)
```

```errors
'larger' needs T: ord, and T is not ord: declare comptime T: ord
```

(The outer call is given what the refused inner one makes, and says nothing more.)

#### At the call

A type argument, written or inferred, is of the class its parameter declares, or the call is refused where it is written. The generic's body is not looked at again:

```ents
type Pt = (q: i32, r: i32)
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, x: T) -> T => x + x

export func f(a: Pt, b: Pt) -> Pt => larger(a, b)
export func g(a: bool) -> bool => twice(a)
export func h(a: u32#8) -> u32#8 => twice(u32#8, a)
```

```errors
'larger' needs T: ord, and Pt is not ord
'twice' needs T: int, and bool is not int
'twice' needs T: int, and u32#8 is not int
```

With `a: u32#8`, `twice(a)` infers `twice(u32, a)` and succeeds ([3.3](#33-variables)).

#### Errors in an instance

A body that checks where it is declared checks in every instance, but for what depends on the numbers an instance is given ([8.7](#87-comptime-value-parameters)): that an index or a range is proven by a length, that a length is legal ([2.12](#212-limits)), and that comptime arithmetic has a value (an integer division by a constant 0). The declaration says what is wrong for every number, also where nothing calls the generic ([8.7](#87-comptime-value-parameters)), and these are checked in each instance. So is what follows from a proof: after `assert s.len > 4`, `&s[n]` is a `*T` for an `n` of 2 and a `?*T` for one of 9, so `let p = &s[n]` and then `p = none` is an error in the first instance and none in the second. Such an error is reported at the line of the generic's body where it occurs, with the types and numbers as they are in that instance, followed by the instance:

```ents
func third(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]

data two = [1:u32, 2]
data five = [1:u32, 2, 3, 4, 5]

export func f() -> u32 => third(five) + third(two)
```

```errors
index 2 out of bounds for *[2]u32, in third(n = 2)
```

Each instance is checked once, so its errors appear once however many calls use it. A module's own errors are listed first. Then come those of its instances, in the order the instances are made: first those the module's own calls require, in the order of those calls in the file (a call in a test included), then those that the bodies of these instances require, and so on, level by level.

The command line also prints the call that first asked for the instance and, where that call is itself in an instance, the call that asked for that one, four of them at most. The editor shows them as the error's related locations.

```text
lengths.ents:1:53: index 2 out of bounds for *[2]u32, in third(n = 2)
  required from lengths.ents:6:41
```

A mistake of the body is said once, where it is declared, and hides none of what an instance's arguments make wrong in another statement. An instance says nothing more of a statement that is refused at the declaration, where its error is the same one or waits for it:

```ents
func head(comptime T: type, x: *T) -> *[4]u8 {
  let size = siz                                 // the declaration's
  return x as *[sizeof(T)]u8                     // an instance's: right for a u32
}

export func a(x: *u32) -> u8 => head(x)[0]
export func b(x: *u16) -> u8 => head(x)[0]
```

```errors
unknown identifier 'siz'
cannot assign *[2]u8 to *[4]u8, in head(T = u16)
```

### 8.4 Instances

An *instance* is one generic function with all its comptime arguments fixed.

- **Identity.** Two calls use the same instance when they name the same generic and their comptime arguments are equal. Types compare structurally, with aliases expanded: `Pt` and the struct `(q: i32, r: i32)` it names are one argument, and so are a type that refers to itself, an alias of it, and its fields written out around it (`Node` and `(next: ?*Node, v: u32)` for `type Node = (next: ?*Node, v: u32)`). The names of a function type's parameters are not part of it. A function given for a comptime function parameter is an argument like a type: two instances are one when their functions are the same function, whatever name a module imports it under (two modules that import one `dbl` as `dbl` and as `twice` share `apply<dbl>`). A nested function given for one is a function like any other: two calls that give the same nested function share an instance, and two nested functions are two instances whatever their bodies; each instance of a generic that holds a nested function has its own nested function, and so makes its own instances of the generics it gives it to ([Nested Functions](#nested-functions)). A number given for a value parameter is one too: two instances are one when theirs are the same number in the parameter's type. Explicit and inferred calls that arrive at the same arguments share the instance, and each call is still checked against the types as it wrote them.
- **Once.** An instance is one function in the output however many calls use it.
- **On demand.** An instance is created by the first call that needs it. A generic nobody calls has no instances; a generic used only from `test` blocks has instances only in test builds.
- **Zero cost.** An instance is the function you would get by writing the generic out by hand for those arguments, and it compiles to the same bytes. A call compiles to one `call` of the instance with only the non-comptime arguments. Nothing exists at run time for a type parameter, for a generic type, or for a generic that is not used. No function tables and no indirect calls are involved. A comptime value parameter is its value of its own type there: in the instance of `func f(comptime n: u32, …)` for 2, `n < 8` is `(2:u32) < 8`, an unsigned comparison as written by hand, where a `2` with no type would be an `i32`'s; a release build folds either to its result.
- **Statics.** A literal laid out in a generic body belongs to each instance separately, as it would in hand-written copies: an `&` literal is one constant cell per instance ([Literals in Memory](#literals-in-memory)), and its run-time parts are stored into that instance's cell. A generic declares no writable cell of its own, since only `data` does and a function declares no `data`: memory an instance writes is a module's `data` or memory it is given or allocates.
- **Recursion.** A generic may call itself or another generic. A generic that instantiates itself with a larger type each time never finishes; the compiler stops with one error after 64 nested instantiations (`too many nested instantiations (64) while instantiating 'f'`), or sooner when one call has led to 1000 instances (`too many instantiations (1000) from one call while instantiating 'f'`) or to type arguments many times the size of its own (`type arguments grow without end while instantiating 'f'`). Each shows how the chain went: its first instances, `f(T = u8) → f(T = *u8) → f(T = **u8) → …`, and the first call whose value argument wrapped, if one did ([8.7](#87-comptime-value-parameters)). A type argument written in ordinary code may be of any size.
- **Limits.** A module has fewer than 2^24 (16777216) instances of its generics, and a generic is declared within the first 2^28 bytes (256 MiB) of its file. A call past either is `cannot instantiate 'f': the source is too large or has too many instances`.
- **Place and names.** In the output a generic's place is taken by its instances, in the order of their names. In WAT an instance is named after the generic and its arguments, `$larger<u32>`, `$head<''u8>`, `$sort<i32|ascending>`, `$push<8|u32>` (a number in decimal); a type is spelled by its structure, as types are structural, so `insertion_sort` given `Rec = (key: u32, name: []u8)` and `by_key` is `$insertion_sort<<key:u32|name:''u8>|by_key>`; the exact spelling is not part of the language and names do not reach the `.wasm` file.

```ents
func bytes(comptime T: type, n: u32) -> u32 => n * sizeof(T)
func fact(comptime T: int, n: T) -> T => if n <= 1 { 1 } else { n * fact(T, n - 1) }

export func a() -> u32 => bytes(u64, 3) + bytes((u32, u16), 2)   // 24 + 12
export func b() -> u64 => fact(u64, 20)

test "each instance has its own sizeof, and recursion ends" {
  assert a() == 36
  assert b() == 2432902008176640000
}
```

```ents
type Node = (next: ?*Node, v: u32)

func keep(comptime T: type, x: T) -> T => x
func apply(comptime g: (Node) -> u32, n: Node) -> u32 => g(n)
func get(x: (next: ?*Node, v: u32)) -> u32 => x.v

export func a(n: Node) -> u32 => keep(Node, n).v
export func b(n: Node) -> u32 => keep((next: ?*Node, v: u32), n).v   // the same instance
export func c(n: Node) -> u32 => apply(get, n)                      // get takes a Node
```

A recursion whose type argument grows with each level is stopped where it asks for the next level:

```ents
func nest(comptime T: type, x: T) -> u32 => nest((x, x))

export func f() -> u32 => nest(1:u8)
```

```errors
type arguments grow without end while instantiating 'nest'
```

**In the editor.** What a name in a generic's body is depends on the instance, and the editor (hover in the language server, and the `hover`, `definition` and `references` commands) shows what each instance makes of it:

- A parameter or local shows the type it is declared with, in terms of the type parameters, and its type in each instance: `x: T — in index_of(T = u32): u32; in index_of(T = f64): f64`. A local whose type is not written is shown in terms of the type parameters where its types in the instances differ as one type parameter's arguments do, and otherwise as each type it is (`f32 or i64`); so it is also where two type parameters are bound alike in every instance, since which one it follows cannot be told. A field after a point is the member in each instance.
- A type parameter shows what each instance binds it to; a value parameter, its declared type and the number each instance was given (`n: u32 — in sum(n = 4): 4; in sum(n = 8): 8`); a comptime function parameter, the function each instance was given.
- A call of a comptime function parameter in the body shows the function each instance calls: `eq(y, x)` calls `eq_u32(a: u32, b: u32)` in `index_of(T = u32, eq = eq_u32)` and `eq_f64(a: f64, b: f64)` in `index_of(T = f64, eq = eq_f64)`.
- A generic shows its instances, a call of it the instance it calls, and a method call `x.f(a)` the call `f(x, a)` it is.
- A generic type shows its declaration and its applications (`in Pair(u32): (a: u32, b: u32)`), and its type parameters and fields what each application makes them, also a field of an element it holds (`k` in `items: [*](k: K, v: V)`).

Instances that agree are listed together, and past twelve instances the rest are counted. A generic nothing instantiates has no instance to go by: a call in its body counts as a use of the function of its name, only what is written there (a parameter's type, in terms of the type parameters) is shown, and its type parameters and comptime function parameters are found where they are used. A type parameter shows its class, `T: int`, wherever it is shown.

What "zero cost" does not promise: no inlining unless asked for (a generic `larger` is a call where the builtin `max` is an inline `select`; `inline func larger` puts its body in at each call, [3.5](#35-inlining)), and no merging of instances that happen to compile to the same bytes (`swap` for `u32` and for `i32` are two functions, as two hand-written functions would be).

**Exporting.** `export func larger(comptime T: ord, ...)` is accepted and emits nothing: there is no single function to give the host. It makes the generic importable by other source modules ([8.8](#88-generics-across-modules)). To export an instance, export a function that calls it:

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

export func larger_u32(a: u32, b: u32) -> u32 => larger(a, b)
```

### 8.5 Generic Types

A generic type is a function from types to a type. It is declared with `func`, an upper-case name, its comptime parameters, the result `type`, and after `=>` one type, any type: a struct as here, or `*T`, `[n]T`, another generic type applied:

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)

func last(comptime T: type, v: *Vec(T)) -> T {
  assert v.len > 0
  return v.ptr[v.len - 1]
}
func swapped(comptime A: type, comptime B: type, p: Pair(A, B)) -> Pair(B, A) => Pair(B, A)(p.second, p.first)

export func a(v: *Vec(u32)) -> u32 => last(v)
export func b(v: *(ptr: [*]mut f64, len: u32, cap: u32)) -> f64 => last(v)
export func c(p: Pair(u8, u64)) -> Pair(u64, u8) => swapped(p)
export func d() -> u32 => sizeof(Vec(u8)) + sizeof(Pair(u8, u64))     // 12 + 9

test "a pair is swapped, and sizes follow the arguments" {
  let p = c(Pair(u8, u64)(1, 2))
  assert p.first == 2
  assert p.second == 1
  assert d() == 21
}
```

Applying it, `Vec(u32)`, is a type and can be written wherever a type can: a parameter, a result, a field, a cast, `sizeof(Vec(T))`, a `let` annotation, another generic type's body, a type argument. There is no space between the name and the parenthesis (`Vec (u32)` is a syntax error). A generic type's parameters are type parameters, numbers (`func Ring(comptime n: u32, comptime T: type) -> type`, [8.7](#87-comptime-value-parameters)) and functions (`comptime hash: (K) -> u32`, below); a generic type has at least one type or number parameter, and anything else is `generic type 'Vec' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)`. All its arguments are always written: `Vec` alone is not a type (`'Vec' is a generic type: write Vec(T)`), and a wrong count is `Vec expects 1 type argument, got 2`.

A generic type is declared at module level, before or after its uses, and its name is unique among the types of its module. Nothing of it exists at run time: one that is never applied is only parsed, and `export func Vec(comptime T: type) -> type => ...` is accepted and gives the host nothing.

**`Vec(u32)` is an alias with parameters.** It *is* the type `(ptr: [*]mut u32, len: u32, cap: u32)`, not a new, distinct type; this is the rule every type name already follows. A value built as a plain struct with those fields is a `Vec(u32)`; two generic types with the same body are interchangeable and functions instantiated for them share one copy; `Vec(u8)` and `Vec(u32)` differ because their bodies differ, and the error says so with the names:

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(a: *Vec(u8)) -> u32 {
  let b: *Vec(u32) = a
  return b.len
}
```

```errors
cannot assign *Vec(u8) to *Vec(u32)
```

**Functions in a generic type.** A generic type can take comptime function parameters ([8.6](#86-comptime-function-parameters)), `func Set(comptime K: type, comptime hash: (K) -> u32, comptime eq: (K, K) -> bool) -> type`. Its body does not use them: they are part of the type, so that what a value of it was made with goes with it. Each is given by the name of a function of the type the parameter declares, where the type is written, `Set(Cell, hash_cell, eq_cell)`, as for a generic function's comptime function parameter (a function of the module or an import, declared before or after, also where a `type` or a signature above it names the application), and a generic that takes them passes its own on, `*mut Set(K, hash, eq)`. A function whose parameter has such a type finds them there: the function's own comptime function parameters that the type is given are not written in the inferred form of a call or in a method call ([Giving one](#86-comptime-function-parameters)). This is how a container is made with the functions it calls, and is then used with those everywhere:

```ents
func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (counts: [*]mut u32, mask: u32)

func bump(comptime K: type, comptime hash: (K) -> u32, t: Tally(K, hash), k: K) {
  t.counts[hash(k) & t.mask] += 1
}
func count(comptime K: type, comptime hash: (K) -> u32, t: Tally(K, hash), k: K) -> u32 => t.counts[hash(k) & t.mask]

func exact(k: u32) -> u32 => k
func tens(k: u32) -> u32 => k / 10

data a = mut [0:u32; 8]
data b = mut [0:u32; 8]

test "a tally counts by the function it was made with" {
  let ones = Tally(u32, exact)(a as [*]mut u32, 7)
  let decades = Tally(u32, tens)(b as [*]mut u32, 7)
  ones.bump(12)
  ones.bump(15)
  decades.bump(12)
  decades.bump(15)
  assert ones.count(12) == 1
  assert decades.count(12) == 2
  assert count(u32, tens, decades, 19) == 2
}
```

`ones.bump(12)` is `bump(u32, exact, ones, 12)`: `hash = exact` comes from the type of `ones`, and `K = u32` from `exact`, as a function written for the parameter decides type parameters. The instance is `bump<u32|exact>`, one with the call written out.

**The function has the parameter's type**, there as in a call: the types the two signatures name are compared once they are declared, so a function `hash(x: A)` with `type A = u32` further down is a `(u32) -> u32`, whichever comes first. An import is named as it is called: by its local name, or by the import's where it has none (`import "env" "hash" func (x: u32) -> u32` is `hash`). A function found through an argument's type is checked against the generic's parameter as one written out is, with the same error, said at that argument:

```ents
type Counted = Tally(u32, hash)
func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (counts: [*]mut u32, mask: u32)
func wide(comptime hash: (u64) -> u32, t: Tally(u32, hash)) -> u32 => t.mask

type Key = u32
func hash(k: Key) -> u32 => k

func f(t: Counted) -> u32 => t.wide()
func g(t: Counted) -> u32 => wide(hash, t)
```

```errors
'hash' is (u64) -> u32, but 'Tally' needs hash: (u32) -> u32
'hash' is (Key) -> u32, but 'wide' needs hash: (u64) -> u32
'hash' is (Key) -> u32, but 'wide' needs hash: (u64) -> u32
```

The first is `wide`'s own: its signature gives a `(u64) -> u32` for a `Tally(u32, ...)`, which its declaration is checked for once, where it is written.

**The functions make it a type of its own.** Two applications given other functions are two types, however alike their bodies, and neither converts to the other: a `Tally(u32, exact)` is never counted by `tens`. This is the one place where a generic type is more than an alias. A struct written out with the same fields, or an application given no function, still converts to and from one, as for any alias. A generic type whose body is a pointer or a slice keeps its functions where it is made optional, `?Ptr(u32, exact)`, and where `if let` takes the value out. The functions are the same where they are the same function, under whatever name a module imports it.

```ents
func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (counts: [*]mut u32, mask: u32)
func count(comptime K: type, comptime hash: (K) -> u32, t: Tally(K, hash), k: K) -> u32 => t.counts[hash(k) & t.mask]

func exact(k: u32) -> u32 => k
func tens(k: u32) -> u32 => k / 10

func f(t: Tally(u32, exact)) -> Tally(u32, tens) => t
func g(t: Tally(u32, exact)) -> u32 => count(u32, tens, t, 5)
func h(c: [*]mut u32) -> u32 => count((counts: c, mask: 7), 5)
```

```errors
cannot assign Tally(u32, exact) to Tally(u32, tens)
argument 3: cannot assign Tally(u32, exact) to Tally(u32, tens)
cannot infer hash for 'count': no argument is a Tally(K, hash) made with a function for it; write the comptime arguments
```

**Inference sees through a generic type** by matching its body: given a `*Vec(u32)`, the parameter `v: *Vec(T)` is laid over `*(ptr: [*]mut u32, len: u32, cap: u32)` and `T = u32` falls out, however the argument's type was written (function `b` above). A type parameter that the body never uses cannot be inferred and must be written at the call:

```ents
func Tagged(comptime T: type) -> type => (id: u32)
func tag(comptime T: type, t: Tagged(T)) -> u32 => t.id + sizeof(T)

func f(t: Tagged(u8)) -> u32 => tag(t)
```

```errors
cannot infer T for 'tag': 'Tagged(T)' does not use T in its fields; write the type argument
```

**Building a value.** A type that is called constructs a value of it. `Vec(T)(p, 0, cap)` constructs like `Point(1, 2)`, by position or by name; a struct literal where the type is known works as for any struct. A type parameter is opaque ([8.3](#83-requirements)), so `T(a, b)` constructs nothing: a generic that makes its values is given a function that makes them, and one that converts numbers writes `x as T` with `T` of a number class.

```ents
func make(comptime T: type, x: i32) -> T => T(x)
```

```errors
T is not a struct or tuple type: it has no constructor; to convert a number write x as T
```

**Size and layout.** `sizeof(T)` and `sizeof(Vec(T))` are constants in each instance. A struct's size is the sum of its fields' sizes: fields are packed in declaration order with no padding ([9.6](#96-structs-and-slices-in-memory)). `sizeof((bool, u32, []u32))` is 13. A generic type's body is never `extern`: only a `type` declaration gives a struct C's layout.

**Where a container's header lives.** A `Vec(u32)` in a local is three wasm locals and has no address. A function that changes a container takes a pointer to it, so the header lives in memory and the program holds a pointer: `vec(u32, 16)` returns `*mut Vec(u32)`.

```ents
data space = mut [0:u8; 1024]
global top: u32 = 0

func alloc(n: u32) -> u32 {
  let p: u32 = (space as u32) + top
  top += n
  return p
}

func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func vec(comptime T: type, cap: u32) -> *mut Vec(T) {
  let v = alloc(sizeof(Vec(T))) as *mut Vec(T)
  v.* = Vec(T)(alloc(cap * sizeof(T)) as [*]mut T, 0, cap)
  return v
}

func push(comptime T: type, v: *mut Vec(T), x: T) {
  assert v.len < v.cap
  v.ptr[v.len] = x
  v.len += 1
}

func get(comptime T: type, v: *Vec(T), i: u32) -> T {
  assert i < v.len
  return v.ptr[i]
}

test "one vector for each element type" {
  let v = vec(u64, 4)
  push(v, 1 << 40)
  push(u64, v, 7)
  assert v.len == 2
  assert get(v, 0) == 1 << 40
  let names = vec([]u8, 2)
  push(names, "tau")
  assert get(names, 0).len == 3
}
```

**A fixed array for T.** With `T = [3]i32`, `[*]mut T` is `[*]mut [3]i32`, rows of three in place ([Nesting](#nesting)): 12 bytes at a stride of 12, each element a `[3]i32` as `get` above reads it, and `v.ptr[i][2]` one load (the row lies in place, and is indexed there as the `*[3]i32` it is: [Fixed Arrays in Place](#fixed-arrays-in-place)). For pointers to rows that lie elsewhere, say so, `Vec(*[3]i32)`.

A generic type may refer to itself through a pointer or a slice, directly or through another generic type, as any type may ([Types That Refer to Themselves](#types-that-refer-to-themselves)): `List(u32)` inside the body of `List(u32)` is the type being made.

```ents
func List(comptime T: type) -> type => (head: T, next: ?*List(T))

export func second(l: *List(u32)) -> u32 => if let n = l.next { n.head } else { 0 }
```

It cannot apply itself to a type made of its parameters: a type function has no conditions, so each level would be a new type and applying it would never end.

```ents
func List(comptime T: type) -> type => (head: T, next: ?*List(*T))
```

```errors
generic type 'List' refers to itself with a type argument that grows, List(*T): applying it would never end
```

Generic types that hold one another in a chain are not that, however long the chain. The compiler stops at 1000 levels, with `generic types are nested more than 1000 deep in 'G0(u8)'` at the application that was written.

**Errors in the body.** A generic type is checked as its applications, as a generic function is as its instances ([8.3](#83-requirements)): an error its arguments make in its body is the application's, reported at its line in the body, once for each application, with the message naming it (`..., in Ring(0, u32)`, [8.7](#87-comptime-value-parameters)) and the use it was required from as a note. That application is then no type, and what is made of it says nothing more; a module that applied another module's generic type is told at its use, `Ring(0, u32) cannot be applied: ...`. A name the body uses that nothing declares is a mistake of the declaration, said once, where it is, when the type is first applied. Where one application inside another has an error, goes too deep or makes the type too large, the whole type is cut short there, with that one error.

### 8.6 Comptime Function Parameters

A **comptime function parameter**, `comptime before: (T, T) -> bool`, is given a function at compile time, by its name. In the instance a call of the parameter, `before(a, b)`, is a direct `call` of the function given: there is no function pointer, no table and no indirect call. This is how a generic is told what to do (the order a sort sorts by, the step a fold takes, what a visitor does with each element), and each function given makes an instance of its own.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  let p = xs.ptr
  for i in xs.len {
    let x = p[i]
    let j = i
    while j > 0 && before(x, p[j - 1]) {
      p[j] = p[j - 1]
      j -= 1
    }
    p[j] = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b
func descending(a: i32, b: i32) -> bool => a > b

export func up(xs: []mut i32) { xs.sort(ascending) }
export func down(xs: []mut i32) { xs.sort(descending) }

data nums = mut [5:i32, -1, 8, 3]

test "one sort, two orders" {
  up(nums)
  assert nums[0] == -1
  assert nums[3] == 8
  down(nums)
  assert nums[0] == 8
  assert nums[3] == -1
}
```

`up` and `down` call two copies of `sort`, `sort<i32|ascending>` and `sort<i32|descending>`; the first contains `call $ascending` where the generic says `before(...)`, the second `call $descending`. The module is the one with the two sorts written out by hand:

```ents same-wasm
func sort_ascending(xs: []mut i32) {
  let p = xs.ptr
  for i in xs.len {
    let x = p[i]
    let j = i
    while j > 0 && ascending(x, p[j - 1]) {
      p[j] = p[j - 1]
      j -= 1
    }
    p[j] = x
  }
}

func sort_descending(xs: []mut i32) {
  let p = xs.ptr
  for i in xs.len {
    let x = p[i]
    let j = i
    while j > 0 && descending(x, p[j - 1]) {
      p[j] = p[j - 1]
      j -= 1
    }
    p[j] = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b
func descending(a: i32, b: i32) -> bool => a > b

export func up(xs: []mut i32) { sort_ascending(xs) }
export func down(xs: []mut i32) { sort_descending(xs) }

data nums = mut [5:i32, -1, 8, 3]

test "one sort, two orders" {
  up(nums)
  assert nums[0] == -1
  assert nums[3] == 8
  down(nums)
  assert nums[0] == 8
  assert nums[3] == -1
}
```

**Declaring one.**

1. Its type is a function type ([Function Types and Pointers](#function-types-and-pointers)): written out, `(T, T) -> bool`; with no result, `(T) -> ()`; with several, `(u32) -> (lo: u32, hi: u32)`; or a name for one, a `type` (`type Cmp = (i32, i32) -> bool`, declared before or after) or an applied generic type whose body is a function type. It may use the function's type and value parameters. Names written for its parameters and results are not part of the type.
2. Its name starts with a lower-case letter (`a comptime function parameter's name starts with a lower-case letter: write 'comptime before: (T, T) -> bool'`) and is not the name of another parameter (`parameter 'before' is declared twice`).
3. In the body the name is the function given, and hides a function of the module of the same name. A parameter with a builtin's name, `comptime max: (u32, u32) -> u32`, replaces the builtin in the body, and the compiler warns once, where the parameter is declared: `'max' replaces the builtin max in the body of 'app'` ([10](#10-builtin-functions)).

```ents
func sort(comptime T: type, xs: []mut T, comptime Before: (T, T) -> bool) { }
func keep(comptime T: type, x: T, comptime f: (T) -> T, f: u32) -> T => x
```

```errors
a comptime function parameter's name starts with a lower-case letter: write 'comptime before: (T, T) -> bool'
parameter 'f' is declared twice
```

**Giving one.** The argument of a comptime function parameter is written in both forms of a call ([8.2](#82-calling-a-generic-function)): `sort(xs, ascending)` is the inferred form of `sort(i32, xs, ascending)`, and `xs.sort(ascending)` is the method form of either ([4.9](#49-method-call-syntax)). Leaving it out is a wrong count of arguments: `'sort' expects 2 arguments, or 3 with its type argument written; got 1`. A generic whose only comptime parameters are functions has the one form. The exception is a parameter that a generic type of another parameter is given, `hash` in `s: *mut Set(K, hash, eq)` ([Functions in a generic type](#85-generic-types)): it is left out with the type parameters, and is the function the argument's type was made with. Written out, every comptime argument is written, and a function other than that one makes the argument the wrong type. The argument is one of:

- the name of a function declared at module level in this module, before or after the call;
- the name of an imported function, from the host or from another source module ([8.8](#88-generics-across-modules));
- the name of a function a `test` imports, given in that test ([12.4](#124-declarations-in-a-test)): its instance exists in the test build only, and one imported from another source module is that module's function, as above;
- inside a generic, one of its own comptime function parameters, passed on.

Nothing else is a function there: not an expression, not a value of a function type, not a generic function, not a builtin (`abs`, `sqrt`), and not a function declared in a function or a test: a nested function is only called ([Nested Functions](#nested-functions)), so an instance never takes the variables of its caller, and is the same function whoever calls it. Such a function is, for `xs.sort(closer)`, `argument 1 of 'sort' must be a function declared at module level: 'closer' is declared in a function` (`... in a test` for one a test declares); declare it at module level, with what it uses as parameters, or write the loop with a nested function called directly. The argument is a name, never evaluated: nothing of it is left for run time.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }

export func by_distance(xs: []mut i32, center: i32) {
  func closer(a: i32, b: i32) -> bool => abs(a - center) < abs(b - center)
  xs.sort(closer)
}

test "t" {
  func ascending(a: i32, b: i32) -> bool => a < b
  data space = mut [3:i32, 1, 2]
  sort(space, ascending)
}
```

```errors
argument 1 of 'sort' must be a function declared at module level: 'closer' is declared in a function
argument 2 of 'sort' must be a function declared at module level: 'ascending' is declared in a test
```

Each instance of a generic has its own nested functions, `over<u32>.big` and `over<f64>.big` here:

```ents
func over(comptime T: ord, xs: []T, limit: T) -> (count: u32) {
  count = 0
  func big(x: T) -> bool => x > limit
  for x in xs {
    if big(x) { count += 1 }
  }
}

data small = [1:u32, 5, 9]
data wide = [0.5, 2.5]

test "each instance of a generic has its own nested functions" {
  assert over(small, 4:u32) == 2
  assert over(wide, 1.0) == 1
}
```

**Its type is exactly the declared type**, with the call's type and value arguments put in: the same parameter types and the same result types, in order. Names of parameters and results do not count. A function whose types only convert to the declared ones is refused, so one that takes a `u64` where the parameter says `u32`, or returns a `u8` where it says `u32`, is an error. A range is part of a type here: a `func r8(x: u32#8) -> u32` is refused for `comptime f: (u32) -> u32` (`'r8' is (u32#8) -> u32, but 'apply' needs f: (u32) -> u32`), and so is a `(u32) -> u32#8` for it, and a `(u32) -> u32` for a `(u32#8) -> u32`. The one relaxation: a function that lists a struct's fields as its results, `-> (sum: f64, n: u32)`, is one that returns the struct.

**It decides type and value parameters** as any argument does ([8.2](#82-calling-a-generic-function)): the first parameter, left to right, whose type mentions `T` and whose argument has a type decides `T`, and a function's type is matched by its parameter types, or else by its result. In `twice(inc, 5)` below, `T = u32` comes from `inc`, and the `5` is then a `u32`; in `primes.each(add)`, `T = u32` comes from `primes`, and `add` must then be a `(u32) -> ()`.

```ents
global total: u32 = 0

func add(x: u32) { total += x }
func inc(x: u32) -> u32 => x + 1

func each(comptime T: type, xs: []T, comptime visit: (T) -> ()) {
  for x in xs {
    visit(x)
  }
}
func twice(comptime T: type, comptime f: (T) -> T, x: T) -> T => x.f().f()

data primes = [2:u32, 3, 5, 7]

test "a visitor, and a function that decides T" {
  primes.each(add)
  assert total == 17
  assert twice(inc, 5) == 7
  assert twice(u32, inc, 0) == 2
}
```

A step that lists the fields of the struct it returns:

```ents
type Stats = (sum: f64, n: u32)

func fold(comptime step: (Stats, f64) -> Stats, xs: []f64) -> (stats: Stats) {
  stats = Stats(0.0, 0)
  for x in xs {
    stats = step(stats, x)
  }
}
func add(s: Stats, x: f64) -> (sum: f64, n: u32) => (s.sum + x, s.n + 1)

data samples = [1.5, 2.5, 4.0]

test "a step that returns Stats by its fields" {
  let s = fold(add, samples)
  assert s.n == 3
  assert s.sum == 8.0
}
```

The arguments that are not functions, or not of the type, are errors at the call: they are reported with the bodies of functions, before any error in an instance, and the call makes no instance. A message numbers an argument by its place in the call as written, the receiver of a method call not counted: `twice(abs, x)` and `x.twice(abs)` are `argument 1 of 'twice' ...`, and `twice(i32, abs, x)` is `argument 2 of 'twice' ...`:

```ents
func twice(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(f(x))
func inc(x: u32) -> u32 => x + 1
func widen(x: u64) -> u32 => x to u32
func narrow(x: u32) -> u8 => x as u8
func pick(comptime T: type, a: T) -> T => a

func a(x: u32) -> u32 => twice(u32, widen, x)
func b(x: u32) -> u32 => twice(u32, narrow, x)
func c(x: i32) -> i32 => twice(i32, abs, x)
func d(x: u32) -> u32 => twice(u32, pick, x)
func g(x: u32) -> u32 => twice(x)
```

```errors
'widen' is (u64) -> u32, but 'twice' needs f: (u32) -> u32
'narrow' is (u32) -> u8, but 'twice' needs f: (u32) -> u32
argument 2 of 'twice' must be the name of a function: f is a comptime function parameter
argument 2 of 'twice' must be the name of a function: f is a comptime function parameter
'twice' expects 2 arguments, or 3 with its type argument written; got 1
```

A function declared in a `test` cannot be given, as no nested function can; a function a test imports can ([12.4](#124-declarations-in-a-test)).

**In the instance** the parameter is the function given. A call of it, `f(x)`, or `x.f()` as a method, is a direct call of that function, with that function's parameter and result types. A name the declared type gives a result is therefore not there when the function's results have other names, or none, and a body that reaches a result by name is an error in the instances where it is not there. A result reached by its position, `f(n).1`, is there in every one:

```ents
func second(comptime f: (u32) -> (x: u32, y: u32), n: u32) {
  let y = f(n).y
}
func pair(n: u32) -> (u32, u32) => (n, n + 1)

export func a(n: u32) { second(pair, n) }
```

```errors
no field 'y' on type (u32, u32), in second(f = pair)
```

**It is not a value.** Inside the generic the parameter can be called, and passed on for a comptime function parameter of a generic (another one, or the same one); nothing else. It cannot be stored in a variable, compared, or given for a parameter that is not `comptime`:

```ents
func apply(f: (u32) -> u32, x: u32) -> u32 => x
func inc(x: u32) -> u32 => x + 1

func g(comptime f: (u32) -> u32, x: u32) -> u32 => apply(f, x)
func h(comptime f: (u32) -> u32, x: u32) -> bool => f == inc
func k(comptime f: (u32) -> u32, x: u32) -> u32 {
  let saved = f
  return saved(x)
}

export func a(x: u32) -> u32 => g(inc, x)
export func b(x: u32) -> bool => h(inc, x)
export func c(x: u32) -> u32 => k(inc, x)
```

```errors
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
```

**Instances.** The function given is one of the instance's comptime arguments ([8.4](#84-instances)): `sort<i32|ascending>` and `sort<i32|descending>` are two functions in the output, and two calls that give the same function (with the same other comptime arguments) share one instance. A function with a comptime function parameter is generic even when it has no type or value parameter ([8.1](#81-compile-time-parameters)): `export` makes it importable by other source modules and gives the host nothing, and each function it is given makes an instance of its own, `$each<note>`. In the editor, the parameter shows the function each instance was given: `f: (u32) -> u32 — in app(f = inc): inc(x: u32) -> u32; in app(f = dec): dec(x: u32) -> u32`.

**Not implemented: function values at run time.** A parameter of a function type without `comptime` would be a function passed at run time and called indirectly. The language does not have such values ([Function Types and Pointers](#function-types-and-pointers)): calling one is `calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called`. A function that calls a function it is given takes it as a comptime parameter.

### 8.7 Comptime Value Parameters

A **value parameter**, `comptime n: u32`, is given a number at compile time. Inside the function `n` is that number. It can stand where a number can, and it can size a type: `[n]T` is an array of `n` elements, `*[n]T` a pointer to one, `u32#n` a number below `n`. Each number the function is called with makes an instance of its own, so a length that is a value parameter is part of the instance's types, and whatever the compiler proves from a length written as a number it proves from `n`.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> (total: u32) {
  total = 0
  for i in n {
    total += xs[i]
  }
}

data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36, 49, 64]

export func a() -> u32 => sum(primes)          // n = 4, from *[4]u32
export func b() -> u32 => sum(8, squares)      // n written
export func c() -> u32 => sum(2 + 2, primes)   // the instance of a

test "each length is its own function" {
  assert a() == 17
  assert b() == 204
  assert c() == 17
}
```

compiles to exactly the module this does:

```ents same-wasm
func sum_4(xs: *[4]u32) -> (total: u32) {
  total = 0
  for i in 4 {
    total += xs[i]
  }
}
func sum_8(xs: *[8]u32) -> (total: u32) {
  total = 0
  for i in 8 {
    total += xs[i]
  }
}

data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36, 49, 64]

export func a() -> u32 => sum_4(primes)
export func b() -> u32 => sum_8(squares)
export func c() -> u32 => sum_4(primes)

test "each length is its own function" {
  assert a() == 17
  assert b() == 204
  assert c() == 17
}
```

In `sum<4>` the loop counter is a `u32#4` and `xs` is a `*[4]u32`, so `xs[i]` is read without a check, as it is in `sum_4`.

Rules:

1. A value parameter is written `comptime n: u32` in the parameter list of a module-level `func`, as every comptime parameter is ([8.1](#81-compile-time-parameters)). Its type is an integer type, `i8` to `i64` or `u8` to `u512`, written out or named, and may carry a range: `comptime n: u32#65` takes the numbers below 65. The type says which numbers the parameter takes, and in the body `n` is the typed literal of the number with that type ([below](#inside-the-function)).
2. Its name starts with a lower-case letter, as every value's does (`a value parameter's name starts with a lower-case letter: write 'comptime n: u32'`). A type parameter's starts with an upper-case one.
3. A function with a value parameter is a generic function: it can only be called, its body is checked where it is declared and what its numbers decide in each instance ([8.3](#83-requirements)), and nothing of it is emitted until it is called.
4. Comptime parameters may stand anywhere in the list, and a parameter's type may use any of them. By convention they come first, in the order a type writes them: `n` before `T`, as in `[n]T`. The type of a value parameter may use the others too, in a function and in a generic type: `comptime n: u32, comptime m: u32#(n + 1)` takes an `m` of at most `n`, so `f(300, 301, x)` is `argument 2: cannot assign int(301) to u32#301`. One whose own number its type would need, itself or through another's, is refused (`the type of comptime parameter 'm' needs its own number`).
5. A value parameter's name is not the name of another parameter (`parameter 'n' is declared twice`), nor of a `def` of the module (`comptime parameter 'n' has the name of a def declared in this module`; a `def` a `test` declares is not one), and the body does not bind it again (`let n`, `for n in`, an `if let n`), as for any parameter. It may have the name of a global or a function of the module, which it hides in the body, as any parameter does.
6. A parameter that is not `comptime` cannot size a type: `func f(len: u32, p: *[len]u8)` is `array length must be a compile-time constant: 'len' is a parameter; to give it at compile time, write comptime len: u32`.

#### Inside the function

In an instance, the number the call gave replaces the name `n` without changing how the expression groups. For example, `-n to f32` means `-(n to f32)`, which gives negative zero when `n` is 0. In `-0 to f32` the integer literal is zero, so the conversion gives positive zero.

- **It is the typed literal of its number.** In an instance, `n` is exactly `V:T` written by hand, `V` the number and `T` the type the parameter is declared with: `8:u32` for `comptime n: u32` given 8, `8:u32#65` for `comptime n: u32#65`, `(-3):i32` for `comptime k: i32` given -3. Every rule of a typed literal holds for it ([Integer Literals](#integer-literals)), so an instance compiles to the function written with `V:T`, byte for byte. It has its type: `let k = n` makes `k` a `u32`, `n as u64` and `n to f64` convert the `u32` (also with `n = 4294967295`), and `id(n)`, for `id(comptime T: type, x: T)`, is `id(u32, n)`. Where a value of another type is wanted it converts as a `u32` value does: it widens (`x < n` with `x: u64`, `let w: u64 = n`), and, as a typed unsigned constant's range is its value ([Ranged Integers](#ranged-integers)), `let y: u8 = n` takes 8 and refuses 300 (`cannot assign u32 to u8: 300 does not fit`), and `Ring(n, T)` takes it for a `u32#2147483649`. A signed one has its type's rules: `(-1):i8` is no `u8`, as no `i8` is. A `def`'s number is untyped, and stays the number it is.
- **Arithmetic on it is constant arithmetic**, as on `8:u32`: in its type, each step exact, and folded, so `n * 2`, `-k` and `k to f64` compile to the number they make. A step that doesn't fit its type is an error of the instance ([4.1](#constants-do-not-wrap)): `n + 1` with `n = 4294967295`, `-n` with `comptime n: u8` given 5, and `n - 1` with `n = 0`, also in a branch that isn't taken then. The error names the instance: `-1 does not fit u32: ..., in f(n = 0)`. To have the number, use a wider or a signed type, `(n as u64) + 1`. And `x / n` with `n = 0` traps when it runs, as `x / (0:u32)` does ([4.1](#41-arithmetic-operators)). A shift has its value's type whatever its count's ([4.2](#42-bitwise-operators)): `128 >> n` shifts an `i32`. A loop count, an index and a many-pointer's step take integers of at most 32 bits, so `for i in n` with `comptime n: u64` is `a loop count must be an integer of at most 32 bits, not u64`.
- **It is not a variable.** `n = 3`, `n += 1` and `(n, x) = ...` are errors (`cannot assign to 'n': it is a comptime value parameter`, `cannot assign to 'n': it is a comptime value parameter`), and so is a binding that reuses its name; each is reported once, where the generic is declared, as any mistake in a body is ([8.3](#83-requirements)).
- **In a type** it is a length or a bound: `[n]T`, `*[n]T`, `*mut [n]T`, `[n][m]T`, `*[n][m]T` ([Nesting](#nesting)), `u32#n`, and an argument of a generic type, `Ring(n, T)`. Any constant expression may stand there: `[n * 2]T`, `[(n + 31) / 32]u32`, `[n * sizeof(T)]u8`, `u32#(n + 1)`. A length is written between the brackets; a bound follows `#` directly when it is a name or a number, and in parentheses otherwise.
- **Every rule about a number holds for it**, because in the instance it is one: `for i in n` counts with `i: u32#n` ([Ranged Integers](#ranged-integers)); for an unsigned `x`, `x % n` is a `u32#n` and `x & (n - 1)` is a `u32#n`; `v[n - 1]` is a constant index; `[0:u8; n]` is `n` zeros; `sizeof([n]T)` is `n * sizeof(T)`; `.len` of a `*[n]T` is `n`. So does every rule about the number `0`, where a body is instantiated with it ([Bounds](#bounds)).
- **A test of it is an ordinary `if`.** There is no compile-time `if`: `if n == 0 { ... } else { ... }` is in every instance with both branches, each checked there, and compiles to the test of a constant that the instance written by hand would have.
- **A field's name is not a use of it.** In `func G(comptime n: u32) -> type => (n: u32, items: [n]u8)`, `G(3)` is `(n: u32, items: [3]u8)`, and in a body `p.n` and the literal `(n: 1, m: n)` name the field `n`. The shorthand `P(n:)` is the one place where the name gives both the field and its value.

```ents
func last(comptime n: u32, comptime T: type, v: [n]T) -> T => v[n - 1]
func rotl(comptime k: u32, x: u32) -> u32 => (x << k) | (x >> (32 - k))

export func a(x: f64) -> f64 {
  let v: [3]f64 = [x, 2.0, x * 3.0]
  return last(v)                                // n = 3, T = f64, from [3]f64
}
export func mix(a: u32, b: u32) -> u32 => rotl(7, a) ^ rotl(13, b)

test "the last of three, and two rotations" {
  assert a(2.0) == 6.0
  assert mix(1, 0) == 128
  assert mix(0, 1) == 8192
}
```

`last<3|f64>` takes the three values of `v` in three registers and returns the third; `rotl<7>` shifts by `7` and by `32 - 7` (the language's `x <<< k` is one instruction; `rotl` spells it out to show `n` in arithmetic). A value array is held in registers, so it is indexed by constants only, in a generic as anywhere ([2.4](#24-fixed-arrays-value-type)): `v[n - 1]` is one, and `v[i]` in `for i in n` is not.

An instance is the function written with `V:T` in place of `n`, byte for byte:

```ents
func id(comptime T: type, x: T) -> T => x
func widen(comptime n: u32) -> u64 => n as u64
func next(comptime n: u32) -> u64 {
  let k = (n as u64) + 1                        // n + 1 is no u32 for the largest
  return k
}
func same(comptime n: u32) -> u32 => id(n)      // id(u32, n)
func below(comptime n: u32, x: u64) -> bool => x < n
func neg(comptime n: u8) -> i32 => -(n as i32)
func mask(comptime k: u32, x: u32) -> u32 => x & ((1:u32 << k) - 1)

export func a() -> u64 => widen(0xffffffff)
export func b() -> u64 => next(0xffffffff)
export func c() -> u32 => same(7)
export func d(x: u64) -> bool => below(8, x)
export func e() -> i32 => neg(5)
export func f(x: u32) -> u32 => mask(4, x)

test "a value parameter is its typed literal" {
  assert a() == 4294967295 && b() == 4294967296 && c() == 7
  assert d(3) && !d(8)
  assert e() == -5 && f(0xff) == 15
}
```

```ents same-wasm
func id_u32(x: u32) -> u32 => x
func widen_ffffffff() -> u64 => (0xffffffff:u32) as u64
func next_ffffffff() -> u64 {
  let k = ((0xffffffff:u32) as u64) + 1
  return k
}
func same_7() -> u32 => id_u32(7:u32)
func below_8(x: u64) -> bool => x < 8:u32
func neg_5() -> i32 => -((5:u8) as i32)
func mask_4(x: u32) -> u32 => x & ((1:u32 << 4:u32) - 1)

export func a() -> u64 => widen_ffffffff()
export func b() -> u64 => next_ffffffff()
export func c() -> u32 => same_7()
export func d(x: u64) -> bool => below_8(x)
export func e() -> i32 => neg_5()
export func f(x: u32) -> u32 => mask_4(x)
```

Its range is its value, as a typed literal's is ([Ranged Integers](#ranged-integers)), and a signed one and a 64-bit one have their types' rules:

```ents
func small(comptime n: u32) -> u8 => n
func sign(comptime k: i8) -> u8 => k
func count(comptime n: u64) -> (passes: u32) {
  passes = 0
  for _ in n { passes += 1 }
}
export func a() -> u8 => small(200)
export func b() -> u8 => small(300)
```

```errors
cannot assign i8 to u8
a loop count must be an integer of at most 32 bits, not u64
cannot assign u32 to u8: 300 does not fit, in small(n = 300)
```

`sign` and `count` are refused where they are declared, as no `i8` is a `u8` and no `u64` a loop count; `small` only where it is given a number that does not fit.

#### Calling a function with value parameters

The two forms of [8.2](#82-calling-a-generic-function) hold, with value parameters counted with the type parameters: if a function has `P` parameters of which `K` are type or value parameters, a call with `P` arguments is explicit and a call with `P - K` arguments is inferred. A comptime function parameter is written in both forms.

**Explicit.** The argument of a value parameter is a **compile-time constant**, the same kind of expression that may stand in a length: a number (`8`, `0x40`, `8:u32`, `'a'`), a `def`, a value parameter of the enclosing generic, `sizeof` of a type (also of a type parameter), the `.len` of a `*[N]T`, and arithmetic, bitwise operators and shifts on these. A cast of a constant is one (`4 as u32`, [Explicit Casts](#explicit-casts)). A variable, a global, a call or the address of `data` is not one: `argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter`. It is checked against the parameter's type as any argument is, by its exact value (`sum(0 - 1, p)` is `argument 1: cannot assign int(-1) to u32`), and the instance gets the value it has in that type: `~0` for a `comptime m: u8` is 255.

**Inferred.** A value parameter is found from the other arguments as a type parameter is: going through the parameters left to right, the first one whose written type has `n` as a length, and whose argument has a length in that place, decides it.

| Parameter | Argument | Result |
|---|---|---|
| `*[n]T`, `*mut [n]T` | `*[8]u32`, `*mut [8]u32` (a `data` array; a string `"abc"` is a `*[3]u8`) | `n = 8` |
| `[n]T` | a `[3]f64` held in registers | `n = 3` |
| `*[n][m]T` | `*[2][3]i32` | `n = 2`, `m = 3` |
| `*Ring(n, T)` | a pointer to a struct of `Ring`'s shape | `n` from the field `items: *mut [n]T` |
| `(*[n]u8, u32)` | a tuple `(buf, 1)` | `n` from its typed part |
| `comptime f: (*[n]u8) -> u32` | a function `g(p: *[8]u8) -> u32` | `n = 8`: a function argument decides as any argument does ([8.6](#86-comptime-function-parameters)) |
| `*[n]u8` | `&["ab"; 2]`, `&["ab", "cd"]` | `n = 4`: a string among bytes is its bytes |
| `*[n]T` | a slice `[]u32`, a `[*]u32`, a `*[!]u32` | nothing: there is no length in the type, or not one of that shape |
| `*[n]T` | a `[4]u32` held in registers | nothing: it has no address ([2.4](#24-fixed-arrays-value-type)), so it matches no pointer, as for `T`; written out, `sum(4, v)` is `argument 2: cannot assign [4]u32 to *[4]u32` |
| `*[n * 2]u8` | `*[8]u8` | nothing: only a length that is the name alone decides (`[n * 2] does not decide n`, or, for a length in a generic type's body, `'Grid(n, T)' has no length that is n alone`) |
| `u32#n` | a `u32#8` | nothing, since only array lengths infer value parameters |
| `*[n]u32` | an array literal `[1, 2, 3]` | nothing: literals never decide ([8.2](#how-type-parameters-are-inferred), rule 3) |

A number found this way is checked against the parameter's type, as a written one is: with `first(comptime n: u8, p: *[n]u8)`, `first(big)` for a `big` of 300 bytes is `cannot infer n for 'first': the argument gives 300, which is not a u8`.

Every other argument is then an ordinary argument of the instance, with the same conversions and the same errors: `join("hel", "lo", big)` below, with a `big` of 8 bytes, is `argument 3: cannot assign *mut [8]u8 to *mut [5]u8`. Nothing is guessed: a value parameter that no argument decides has to be written, and so do the other type and value parameters of that call, since there is no form that writes some of them.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0

func f(xs: []u32) -> u32 => sum(xs)
func g(x: u32, p: *[4]u32) -> u32 => sum(x, p)
```

```errors
cannot infer n for 'sum': a []u32 has no length in its type; write the value argument, as in sum(8, ...)
argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter
```

#### Arithmetic in types, and when two types are the same

A length or a bound may be any compile-time constant (as for an explicit argument, above). It is computed in each instance, as any constant is: each step is exact and has to fit its type ([4.1](#constants-do-not-wrap)), and `sizeof(T)` is a `u32`, as a parameter `comptime n: u32` is. That is one rule for a signature, a body, a generic type, its arguments and a function's: with `n` 0, `[n - 1]u8`, `Buf(n - 1, u8)` and `pow(x, n - 1)` are each `-1 does not fit u32`. With `n` 4294967295, `u32#(n + 1)` is an error in the same way, and the whole `u32` is written `u32#((n as u64) + 1)`. Two types are the same when they are the same with their lengths computed, as types always are: in an instance where `n` is 4, `[n * 2]u8`, `[2 * n]u8`, `[n + n]u8` and `[8]u8` are one type. Where a generic's body is checked once ([8.3](#83-requirements)), a value parameter, and the size of a type parameter, may be any number, and a question about one is answered yes where some number may make it so: that an index or a range fits a length (`x[i]` of a `*[n]u32`), that two lengths or two ranges agree (`[a + b]u8` and `[b + a]u8`), that a length is legal, that a constant or a step of it fits a type (`n - 5`), that a divisor is not 0 (`x / (n / 3)`). Each instance answers it with its numbers. What is wrong all the same is wrong for every number, and is the declaration's error, whether or not anything calls the generic:

```ents
func clear(comptime n: u32, v: *mut u32#n) { v.* = true }
func same(comptime n: u32, a: *[4]bool) -> *[4]u32 => a
func last(comptime n: u32, comptime T: type, p: *[n]T, len: u32) -> T => p[len - 1]
func first(comptime n: u32, p: *[0]u32) -> u32 => p[0]
func end(comptime n: u32, p: *[n]u8) -> u8 => p[n]
func fifth(comptime n: u32, p: *[n]u32) -> u32 => p[4]
```

```errors
cannot assign bool to u32#n
cannot assign *[4]bool to *[4]u32
runtime index on *[n]T requires 'if let' or '??'
index 0 out of bounds for *[0]u32
index n out of bounds for *[n]u8
```

`len` in `last` is any `u32`, and no length is past that, so no `n` proves the index. `fifth` is right for an `n` of 5 or more, and says nothing here. A type has its base type for every number, and only its range may be one's: `x & n` fits a `u8` for an `n` below 256, and `x - n` is a plain `u32`, whatever `n` is.

What a number in a type may be is worked out from the least to the most, from the type of each parameter: with `comptime n: u16`, `(n as u32) + 1` is 1 to 65536, so no plain `u32` is a `u32#((n as u32) + 1)`. A step has to fit its type too, so `n + 1` itself, a `u16`, is at most 65535. With `comptime n: u32`, `n + 1` is at most 4294967295, and no plain `u32` is a `u32#(n + 1)` either, while `(n as u64) + 1` may be 4294967296, and then every `u32` is a `u32#((n as u64) + 1)`. A type that no memory holds is an error in every instance that has it, so its numbers are none: in a struct with an `[n]u32` in it, `n` is at most 1073741823. An error gives a length or a bound of a generic type in the function's own parameters: `u32#(k + 1)` of a `W(comptime k: u16)` is `u32#(n + 1)` for a `W(n)`.

```ents
func Stack(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), items: [n]T)

func drop(comptime n: u32, comptime T: type, s: *mut Stack(n, T)) { s.len = s.len - 1 }
func byte(comptime n: u16, p: *[n]u8) -> u8 => p[65535]
func all(comptime n: u32, x: u32) -> u32#((n as u64) + 1) => x
func far(comptime n: u32) -> u32 => (n + 5000000) * 1000

export func f(x: u32) -> u32 => all(4294967295, x)
```

```errors
cannot assign u32 to u32#(n + 1)
index 65535 out of bounds for *[n]u8
this is at least 5000000000 for every number it can be given, which does not fit u32
```

`s.len - 1` wraps at 0, so it is any `u32`, and `n + 1` is at most 4294967295. `all` is right for one number, 4294967295, and that is enough: a declaration is refused only where no number makes it right, since a refusal would take the right instances with it. It stays accepted whether or not a call uses that number, and each other instance is refused where it is called.

Two numbers are compared by how much the one is more than the other, where what both are computed from cancels: `n + 1` is 1 more than `n`, whatever `n` is. So an index of `n` is past the end of an `[n]T`, a `u32#(n + 1)` is no `u32#n`, and no `[n]u8` is an `[n + 1]u8`. A sum, a difference, and a product with a constant are compared so; anything else computed from `n`, such as `n / 2`, is a number of its own, the same wherever it's written the same.

```ents
func Ring(comptime n: u32) -> type => (head: u32#n, items: [n]u8)

func sum(comptime n: u32, p: *[n]u8) -> (total: u32) {
  total = 0
  for i in n + 1 { total += p[i] }
}
func all(comptime n: u32, p: *[n]u8) -> []u8 => p[0..n + 1]
func grow(comptime n: u32, p: *[n]u8) -> *[n + 1]u8 => p
func next(comptime n: u32, r: *mut Ring(n)) { r.head = r.head + 1 }
func step(comptime n: u32, r: *mut Ring(n)) { r.head = (r.head + 1) % n }
func half(comptime n: u32, p: *[n]u8) -> u8 => p[n / 2]
```

```errors
index type u32#(n + 1) may exceed *[n]u8 bounds — narrow the index range to fit, or use '??'
range 0..n + 1 is out of bounds for *[n]u8
cannot assign *[n]u8 to *[n + 1]u8
cannot assign u32#(n + 1) to u32#n
```

`step` is right for every `n`, and `half` for every `n` but 0, so nothing is said of them. What a comparison narrows is the less of two numbers: after `if x < n`, `p[x + 1]` of a `*[n]u8` is past the end for an `x` of `n - 1`, and is an error, while after `if x < m` some `m` makes it right.

The declaration errs on the side of saying nothing. An element that a number picks may be any of them: in `let a = [i, j]`, where `i` and `j` have ranges of their own, `a[n % 2]` is taken to have the one that makes its use right. `n / 2` and `n` are taken apart, so `p[n]` of a `*[n / 2]u8` is each instance's error. What a cast gives, and a size of a `T` of no number class, may be any number, and so may be what the body computes from `n`: `p[n as u8]` of a `*[4]u8` is each instance's error. What a call gives is no constant for any `n`, so `p[id(n)]` needs its proof where it is written, as in a function with no such parameter. A number in an error that the source doesn't write is shown in the function's parameters where it is short, `cannot assign u32#(n + 1) to T`, and otherwise as `_`, with what it depends on: `(_ depends on n)`.

An array held by value has at most 65536 parts ([2.12](#212-limits)), also where a number decides its length. A declaration is refused for that only where the least length is too many, as `[n + 70000]u8` is; its uses are checked for every other:

```ents
func few(comptime n: u32, a: [n * 10000]u8) -> bool => a[0]
func many(comptime n: u32, a: [n + 70000]u8) -> u8 => a[0]
```

```errors
cannot assign u8 to bool
type '[n + 70000]u8' is too large: written out in full it has more than 65536 parts
```

```ents
func join(comptime a: u32, comptime b: u32, x: *[a]u8, y: *[b]u8, out: *mut [a + b]u8) {
  out[..a] = x
  out[a..] = y
}

data buf = mut [0:u8; 5]

export func hello() -> u8 {
  join("hel", "lo", buf)      // a = 3, b = 2; out is a *mut [5]u8, which buf is
  return buf[4]
}

test "joined" {
  assert hello() == 111
}
```

A length is a number from 0 to 4294967295, the most a `u32` `.len` holds, and an array, wherever it is (in registers, in memory, or behind a pointer), has at most 4294967295 bytes: `sizeof([n]T)` is a `u32`, and so is the byte offset of every element a proven index reaches. A bound is at least 1 (`u32#0` would have no values) and at most the number of values its type has (`u8#256` is the same type as `u8`). These hold for types written by hand too.

#### Bounds

What a length proves, it proves in every instance. A ranged index below the length is read and written without a check; an index that is not proven is resolved with `if let` or `??`, or is an error, as in hand-written code ([4.7](#47-bounds-checked-indexing)).

```ents
func get(comptime n: u32, comptime T: type, xs: *[n]T, i: u32#n) -> T => xs[i]

data widths = [3:u16, 1, 4, 1, 5, 9, 2, 6]

export func a(k: u32) -> u16 => get(widths, k & 7)
export func b(k: u32) -> u16 => get(widths, k % 8)

test "indexes proven by their ranges" {
  assert a(2) == 4
  assert a(15) == 6
  assert b(13) == 9
}
```

`get<8|u16>` is one load. The proof is the caller's: `get(widths, k)` with a plain `k: u32` is `argument 2: cannot assign u32 to u32#8`, and `get(widths, k & 15)` is `argument 2: cannot assign u32#16 to u32#8`.

**`n = 0`** is a number like any other, so an instance for it is refused exactly where the same function written by hand for 0 is. `u32#0` is no type, so `get` cannot be made for an empty array (`range bound must be at least 1: u32#0 has no values, in get(n = 0, T = u16)`). A loop `for i in 0` counts with a plain `u32`, since its counter has no values to range over, so nothing it indexes is proven:

```ents
func sum(comptime n: u32, xs: *[n]u32) -> (total: u32) {
  total = 0
  for i in n {
    total += xs[i]
  }
}

data nothing: *[0]u32 = []

export func z() -> u32 => sum(nothing)
```

```errors
runtime index on *[0]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in sum(n = 0)
```

A generic that is meant to work for 0 is written so that no index needs a proof: `for x in xs` loops over the `*[n]u32` itself and works for every `n`. A test of `n` does not help, since both branches are in every instance: `if n == 0 { 0 } else { xs[n - 1] }` is still `index -1 out of bounds for *[0]u32, in last(n = 0)`.

#### Generic types with value parameters

A generic type ([8.5](#85-generic-types)) takes value parameters as a generic function does, and is applied to numbers as to types: `Ring(8, u32)`. All its arguments are written, numbers and types alike, and a wrong count names them all as arguments: `Ring(8)` is `Ring expects 2 arguments, got 1`.

```ents
func Ring(comptime n: u32#2147483649, comptime T: type) -> type => (head: u32#n, count: u32, items: *mut [n]T)

// Adds x after the newest element; when the ring is full, x takes the oldest one's place.
func push(comptime n: u32, comptime T: type, r: *mut Ring(n, T), x: T) {
  r.items[(r.head + r.count) % n] = x
  if r.count < n {
    r.count += 1
  } else {
    r.head = (r.head + 1) % n
  }
}

// The i-th oldest element.
func oldest(comptime n: u32, comptime T: type, r: *Ring(n, T), i: u32#n) -> T => r.items[(r.head + i) % n]

data cells = mut [0:u32; 8]
data log: *mut Ring(8, u32) = mut (0, 0, cells)

export func record(x: u32) { log.push(x) }
export func first() -> u32 => log.oldest(0)

test "the ring keeps the last eight" {
  for i in 10 {
    record(i)
  }
  assert log.count == 8
  assert first() == 2
}
```

`n` is at most 2^31, the values of a `u32#2147483649`: `r.head` is below `n` and `r.count` at most `n`, so `r.head + r.count` never wraps, and `% n` finds the right slot (`Ring(3000000000, u8)` is `argument 1 of 'Ring': cannot assign int(3000000000) to u32#2147483649`). In `push<8|u32>`, `n` is the typed constant `8:u32` ([Inside the function](#inside-the-function)), whose range is its value, `#9`: it fits `Ring`'s `u32#2147483649`, as `Ring(8:u32, u32)` written out does. `Ring(8, u32)` is the struct `(head: u32#8, count: u32, items: *mut [8]u32)`, as any generic type is its body. Its value arguments are computed before it is applied, so `Ring(8, u32)`, `Ring(4 + 4, u32)` and the struct written out are one type; `Ring(16, u32)` is another because its body is (`cannot assign *mut Ring(16, u32) to *mut Ring(8, u32)`). As for type parameters, a value the body does not use makes no difference: with `func Tagged(comptime n: u32) -> type => (id: u32)`, `Tagged(4)` and `Tagged(5)` are one type. `log.push(x)` finds `n` and `T` from `log` by the body of `Ring`, through `items: *mut [n]T`; `head: u32#n` decides nothing. A generic type none of whose fields has a length that is `n` alone, such as `(len: u32#n, ptr: [*]T)` or one with `items: *[n + 1]T`, decides nothing about `n`: the call is `cannot infer n for 'f': 'P(n, T)' has no length that is n alone; write the comptime arguments`, and is written with all of them, `f(4, u32, p)`. It builds a value like any generic type, `Ring(8, u32)(0, 0, cells)`, and a method call writes its comptime arguments after the receiver, `log.push(8, u32, x)`, which is `push(8, u32, log, x)`.

Its value arguments are compile-time constants, as an explicit argument of a generic function is ([above](#calling-a-function-with-value-parameters)), checked against the parameter's type the same way: a `def` declared further down is a number there too, `Small(300)` is `argument 1 of 'Small': cannot assign int(300) to u8` for a `comptime n: u8`, and `Small(300:u32)` is `cannot assign u32 to u8: 300 does not fit`, while the typed `Small(4:u32)` and `Small(sizeof(u64))` fit: a typed unsigned constant's range is its value ([Inside the function](#inside-the-function)). An error that a number makes in the body is the application's ([8.5](#85-generic-types)): with `Ring(0, u32)`, `head: u32#0` is `range bound must be at least 1: u32#0 has no values, in Ring(0, u32)`, with the use as a note. A body that applies its type to numbers that grow is stopped: by the parameter's type, as in `func Grow(comptime n: u32) -> type => (a: u32, next: *Grow(n * 2))` (`argument 1 of 'Grow': cannot assign int(4294967296) to u32, in Grow(2147483648)`), or at 1000 levels, with `next: *Grow(n + 1)` (`generic types are nested more than 1000 deep in 'Grow(1)'`).

A generic type may also hold its array in place, as a field: `Buf(n, T)` below is a length and the `n` elements themselves, not a pointer to them.

```ents
func Buf(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), items: [n]T)

// Adds x at the end; false, with nothing changed, when it is full.
func push(comptime n: u32, comptime T: type, b: *mut Buf(n, T), x: T) -> bool {
  let i = b.len
  return false when i >= n
  b.items[i] = x            // i is a u32#n here: one store, no check
  b.len = i + 1
  return true
}

// The elements it holds.
func filled(comptime n: u32, comptime T: type, b: *Buf(n, T)) -> []T => b.items[0..b.len]

func third(b: Buf(3, u32)) -> u32 => b.items[2]

data held: *mut Buf(3, u32) = mut (0, [0; 3])

test "an array held in place" {
  assert sizeof(Buf(3, u32)) == 16
  assert held.push(4)
  assert held.push(5)
  let sum: u32 = 0
  for x in held.filled() {
    sum += x
  }
  assert sum == 9
  assert held.push(6)
  assert !held.push(7)
  assert third(held.*) == 6
}
```

`Buf(3, u32)` is sixteen bytes in memory, the length and then the three elements, and four values in registers. Where it lies decides how its array is indexed, as for any array field ([9.6](#fixed-arrays-in-place)). Behind a pointer the field has an address and is the `*[n]T` it is there: a ranged index is proven (`b.items[i]` in `push`, where `return false when i >= n` leaves `i` a `u32#n`), an unproven one is resolved with `if let` or `??`, and `b.items[0..b.len]` is a slice of it. Held in registers, as the parameter of `third` is, it has no address and is indexed by constants only ([2.4](#24-fixed-arrays-value-type)): `b.items[2]` is one value, and `b.items[i]` with an `i: u32` is an error. The length is a `u32#(n + 1)` because it reaches `n` when the buffer is full; `u32#n` would say it stays below.

#### Instances

- **Identity.** Value arguments are equal when they are the same number in the parameter's type: `sum(primes)`, `sum(4, primes)` and `sum(2 + 2, primes)` share `sum<4>`.
- **Names.** In WAT a value argument is written in decimal among the others, in the order of the comptime parameters: `$sum<4>`, `$push<8|u32>`, `$shift<-3>`. Instances take the generic's place in the order of their names as text, so `$rotl<13>` comes before `$rotl<7>`. In messages an instance reads `push(n = 8, T = u32)`.
- **Zero cost.** An instance is the generic with each value parameter replaced by its number, and it compiles to the bytes of that function written by hand. Nothing of `n` exists at run time beyond the constants the hand-written function would have, and none is folded that the hand-written one would not fold: `32 - k` in `rotl<7>` is `(i32.sub (i32.const 32) (i32.const 7))` as `32 - 7` is.
- **Statics.** A literal in the body belongs to each instance, as for type parameters: `func zeros(comptime n: u32) -> *[n]u8 => &[0:u8; n]` is one constant cell of `n` bytes for each `n`, laid out once. A buffer of `n` bytes to write is allocated: `zeroed_one([n]u8)`, a `*mut [n]u8`, with the library's stack ([13.4](#134-stack-a-bump-allocator)), as `examples/generics/lengths.ents` does.
- **One copy per number.** Each value is a function of its own, as each type is: `sum` over arrays of five lengths is five functions. A long body that needs the length only for a few proofs can take a slice in a plain function and keep the generic a short wrapper.
- **Recursion.** A generic may call itself with the same arguments; that is run-time recursion in one instance. A recursion on a value parameter that changes does not end: an `if` keeps both of its branches in every instance, so each instance asks for the next. Recurse on a plain parameter instead:

```ents
func pow(comptime e: u32, x: u64) -> u64 => if e == 0 { 1 } else { x * pow(e - 1, x) }

export func cube(x: u64) -> u64 => pow(3, x)
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in pow(e = 0)
```

`pow<3>` asks for `pow<2>`, and so on to `pow<0>`, whose `else` is checked too, and asks for `pow(0:u32 - 1, x)`: -1 is no `u32`. One that counts up, `count(n + 1, x)`, ends at the limits of [8.4](#84-instances) (64 nested instantiations, 1000 from one call), with an error that shows how the chain began.

#### With the rest of the language

- **Arrays of arrays.** A pointer or slice whose element is a fixed array points at rows in place ([Nesting](#nesting)) whatever its lengths are: a `t: *[n][m]T` is `n × m` elements, `t.len` is `n` and `t[i].len` is `m`. Lengths are matched by shape: `*[n][m]T` against a `*[2][3]i32` gives `n = 2`, `m = 3`. The same holds for a type parameter that turns out to be a fixed array ([8.5](#85-generic-types)): `*[n]T` against a `*[2][3]i32` gives `n = 2` and `T = [3]i32`, and the instance's `xs[i]` is a `T`.
- **Modules.** A source import writes a value parameter as it is declared: `"push" func push(comptime n: u32, comptime T: type, r: *mut Ring(n, T), x: T)` (what a generic's import writes is not compared with the export, but for its classes, [7.1](#71-imports)). An instance belongs to the generic's module ([8.8](#88-generics-across-modules)), and a value argument is computed in the module that wrote it, with that module's `def`s.
- **`def`.** A `def` is a number with a name, so it sizes a type wherever it is in scope, in a generic or not: with `def size = 64`, `*mut [size]u8` and `u32#size` are types.
- **In the editor.** A value parameter shows its number in each instance: `n: u32 — in sum(n = 4): 4; in sum(n = 8): 8`.

An array of arrays with value-parameter lengths is read as one written by hand: here `m[i][i]` loads the cell at `(i × n + i) × 4`, both indexes proven by `i: u32#n`.

```ents
func trace(comptime n: u32, m: *[n][n]i32) -> (total: i32) {
  total = 0
  for i in n {
    total += m[i][i]
  }
}

data grid: *[3][3]i32 = [[1, 2, 3], [4, 5, 6], [7, 8, 9]]

export func a() -> i32 => trace(grid)            // n = 3; the second [n] is then checked: a *[3][4]i32 is refused

test "trace" {
  assert a() == 15
}
```

### 8.8 Generics Across Modules

`export func larger(comptime T: ord, ...)` and `export func Vec(comptime T: type) -> type` make a generic importable by other source modules; to the host they give nothing. A source import takes them by name, as any function, or with their declarations written ([7.1](#71-imports)). An export name works for a generic as for any function ([7.2](#72-exports)): `export "biggest" func larger(comptime T: ord, ...)` and `export "Two" func Pair(comptime T: type) -> type` are imported as `"biggest"` and `"Two"`, under those names or any the import gives, and `"larger"` is then `'larger' is not exported from './glib'`. A module beside the library of [`lib/`](../lib/README.md):

```ents
// main.ents, next to lib/
import "./lib/stack" ("mark" "reset")
import "./lib/vec" ("Vec" "vec" "push")

// How many of 0 to n - 1 are odd.
export func odd(n: u32) -> u32 {
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 16)
  for i in n {
    if i % 2 == 1 {
      v.push(i)
    }
  }
  return v.len
}
```

What a generic's import writes, where it writes a declaration, is not compared with the export, but for the classes of its type parameters: the generic is the one the other module declares, with its own signature, and calls are checked against that ([7.1](#71-imports)).

**An instance belongs to the module that declares the generic**, whichever module asks for it: its body's names are that module's names, its errors are reported against that module's source, and its code is emitted with that module's functions. A second module that also pushes to a `Vec(u32)` uses the same instance: the program has one `push<u32>`. A generic type applied in another module is the type its body gives, as in its own. A value argument is computed in the module that writes it, with that module's `def`s.

**How a program is split into modules changes nothing of a generic.** A generic and its callers give the same errors, and compile to the same wasm, in one module and in several. That holds for a caller that is a generic itself and passes its own parameters on, to an imported generic or to an imported generic type, whatever their signatures and bodies take of them (`sizeof(T)`, a length `[n - 1]u8`, a function given to a generic type). Only where an error is said differs, as below.

**A call in a generic body calls a function of the generic's module.** A call in an instance's body, `hash(k)`, is the function of that name in the generic's own module, as in any of its functions; nothing of the module that asked for the instance is looked up. A generic that calls a function the module that uses it provides takes it as a comptime function parameter ([8.6](#86-comptime-function-parameters)): the argument is written where the generic is called, in the module that calls it, and the instance calls that function directly, whatever module it is declared in. So a library provides `hash` and `eq` for the common key types, and a program that keeps a set of its own `Cell` writes a hash and an equality for it and makes the set with them, `Set(Cell, hash_cell, eq_cell)` ([Functions in a generic type](#85-generic-types)):

```ents
// cells.ents, next to lib/
import "./lib/stack" ("mark" "reset")
import "./lib/set" ("Set" "hashset" "add")

type Cell = (x: i32, y: i32)

func hash_cell(c: Cell) -> u32 => ((c.x * 73856093) ^ (c.y * 19349663)) as u32
func eq_cell(a: Cell, b: Cell) -> bool => a.x == b.x && a.y == b.y

// How many distinct cells a walk of n steps over a 5 by 3 board visits.
export func visited(n: u32) -> u32 {
  let scope = mark()
  defer reset(scope)
  let seen = hashset(Cell, 2, hash_cell, eq_cell)
  for i in n {
    seen.add(Cell((i % 5) as i32, (i % 3) as i32))
  }
  return seen.count
}
```

`add<Cell|hash_cell|eq_cell>` and the `slot<Cell|hash_cell|eq_cell>` it calls are functions of `lib/set.ents` that call this module's `hash_cell` and `eq_cell` directly. Two modules that give the same functions, under whatever names they import them, share the instance.

**Errors.** An error in an instance is the generic's module's, at its line in the generic, labelled with the instance, and with the calls it was required from, each in the module of that call. Where the chain of instantiations was started by ordinary code of another module, that module is told too, once, at its call, of the first error of the instance it asked for or of an instance that one's body asked for, however deep; nothing is said at the calls between. For a `lib.ents` whose `third(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]` reads a third element, and a `main.ents` that calls it with two:

```text
lib.ents:1:62: index 2 out of bounds for *[2]u32, in third(n = 2)
  required from main.ents:3:27
main.ents:3:27: third(n = 2) cannot be instantiated: index 2 out of bounds for *[2]u32 (lib.ents:1:62)
```

An error of the generic's body where it is declared is the generic's module's, and every call of the generic in another module is told of it. (What the arguments of a call make wrong beside it is told as above.) So is a call in the body of another generic, which is refused where it is declared in turn. For a `lib.ents` whose `last(comptime n: u32, p: *[n]u8) -> bool => p[0]` gives a byte for a bool:

```text
lib.ents:1:57: cannot assign u8 to bool
main.ents:2:38: last is refused where it is declared (lib.ents:1:57): cannot assign u8 to bool
```

The place in parentheses names the generic's file by its name, or, where another module of the program has a file of that name, by its path from the directory of the file the program is built from (`(x/lib.ents:1:62)`).

Such an error is found when the program is checked: also in a library that was checked on its own and found sound, since what depends on the numbers an instance is given is checked in the instance. An error of the generic's body where it is declared is the library's own, found when it is checked alone. It stops the build like any other. A file checked without the files it imports (the editor's web worker, a reference example) knows an imported generic only by the signature its import writes, and checks calls against that ([7.1](#71-imports)); what an instance's body needs is found when the program is checked.

The containers of [`lib/`](../lib/README.md) are written this way: `lib/vec.ents`, `lib/set.ents`, `lib/map.ents` and `lib/sort.ents` on the bump stack of `lib/stack.ents`, and `lib/fixedvec.ents`, `lib/ring.ents` and `lib/bits.ents` with their capacity in the type. [`examples/containers/main.ents`](../examples/containers/main.ents) uses the first four for a type of its own, and [`examples/containers/fixed.ents`](../examples/containers/fixed.ents) the other three.

### 8.9 Not Implemented

**Not implemented:** none of these is in the language. Each is refused with an error, which keeps its syntax free to be given a meaning.

| Not implemented | What the compiler says |
|---|---|
| A comptime parameter that is a `bool`, a float, a slice or a string, or whose type is a type parameter (`comptime n: T`) | `comptime parameter 'ok' is bool: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)` |
| A string or a `data` block for a value parameter | `argument 1 of 'count' must be a compile-time constant: s is a comptime value parameter` |
| A compile-time `for` or `assert` | A `for` over a value parameter is an ordinary loop in each instance, and an `assert` is checked when the program runs |
| `comptime expr`, anywhere | A syntax error at the `comptime` |
| A default for a comptime parameter, `comptime n: u32 = 16` | A syntax error at the `=` |
| Writing some comptime arguments and inferring the others | A wrong count of arguments: `'push' expects 2 arguments, or 4 with its comptime arguments written; got 3` |
| Inference from the type the call's result is given, `let x: u64 = zero()` | `cannot infer T for 'zero': write the type argument, as in zero(u32)` |
| Inferring a value parameter from a length in arithmetic (`*[n * 2]u8`), from a range (`u32#n`) or from an array literal's count | `cannot infer n for 'set_bit': [(n + 31) / 32] does not decide n, only a length that is n alone does; write the value argument, as in set_bit(8, ...)` |
| A generic function with the name of another function, global, `def`, `data` or import ([One Function per Name](#one-function-per-name)) | `'larger' is already declared` |
| A generic function as a value: stored, or passed for a parameter | `generic function 'larger' must be called` |
| A generic function or a generic type declared inside a `test` block | `a generic function is declared at module level, not inside a test`; `a generic type is declared at module level, not inside a test` |
| A generic type with a parameter that is not `comptime X: type`, an integer or a function (a `bool`), or with no type or integer parameter | `generic type 'Vec' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)` |
| A generic type with a block body or conditions | A syntax error: its body is one type |
| A type parameter applied to arguments, `T(u32)` as a type | `a type parameter cannot be applied` |
| A function written in place, `sort(xs, \|a, b\| a < b)` | A syntax error: `there are no lambdas: declare a nested function, ...` ([Nested Functions](#nested-functions)) |
| An expression for a comptime function parameter | `argument 3 of 'sort' must be the name of a function: before is a comptime function parameter` |
| A comptime function parameter used as a value | `'before' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter` |
| Function values at run time, called indirectly ([Function Types and Pointers](#function-types-and-pointers)) | Calling one: `calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called` |
| Traits, interfaces, or requirements of one's own: classes a program declares, or a class that names functions | No syntax for them: a type parameter has the built-in classes ([8.3](#83-requirements)), and what else a generic needs of a type it is given as comptime function parameters ([8.6](#86-comptime-function-parameters)) |
| Functions run at compile time, and tables they compute, `data crc = comptime fill_crc` ([15.2](#152-comptime-evaluation)) | A syntax error at the `comptime` |

Four of them, in one module:

```ents
func pick(comptime ok: bool, a: u32, b: u32) -> u32 => a
func count(comptime s: u32) -> u32 => s
func zero(comptime T: int) -> T => 0
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

data name = "abc"

func a() -> u32 => count(name)
func b() -> u64 => zero()
func c() -> u32 => larger
```

```errors
comptime parameter 'ok' is bool: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
argument 1 of 'count' must be a compile-time constant: s is a comptime value parameter
cannot infer T for 'zero': write the type argument, as in zero(u32)
generic function 'larger' must be called
```

An `if` on a comptime parameter is an ordinary `if`, with both branches in every instance; a generic that needs another body for some arguments is given the function that differs ([8.6](#86-comptime-function-parameters)).

The rules of this chapter refuse these too; they are not features to come:

| Refused | Error |
|---|---|
| A host import with comptime parameters, of a generic function or a generic type | `a host import cannot have comptime parameters` |
| A length or a bound that is not a compile-time constant, `[len]u8` with a variable | `array length must be a compile-time constant` (for a parameter, with the hint `to give it at compile time, write comptime len: u32`) |
| A generic type that refers to itself with a type made of its parameters, `List(*T)` in `List(T)` | `generic type 'List' refers to itself with a type argument that grows, List(*T): applying it would never end` |
| A generic type that shares its name with a `type`, an enum, a variant or another generic type | `'Vec' is already declared (first declared at 1:6)`, at the one declared second ([How variants are named](#how-variants-are-named)) |
| A generic type without its arguments, or with the wrong number | `'Vec' is a generic type: write Vec(T)`; `Vec expects 1 type argument, got 2` |
| A type that is not generic, applied | `'Point' is not a generic type` |
| A constructor on a type that is not a struct or tuple | `u32 is not a struct or tuple type: it has no constructor; to convert a number write x as T` |
| An array held in registers (a value array, or the array field of a struct held in a variable or parameter) indexed at run time, in a generic as anywhere; behind a pointer an array field is indexed as the `*[n]T` it is there ([9.6](#fixed-arrays-in-place)) | `dynamic index on value type [8]u32 — use a pointer or slice for dynamic access` |

<!-- spec:end -->

### 8.10 How This Is Compile-Time Evaluation

A name bound at compile time is declared at module level (`def n = 64` binds a number, `type Pt = (...)` a type, `func f` a function), or it is a nested function, a function declared in a body and seen in the rest of its block ([Nested Functions](#nested-functions)), or it is a comptime parameter, bound anew by each call of a generic. A compile-time value is a type, a function or a number. The table puts the two kinds of binding side by side; its last column is not in the language ([8.9](#89-not-implemented)):

| Bound at compile time | Declared at module level | Given to a generic | Not implemented |
|---|---|---|---|
| a type | `type Pt = (q: i32, r: i32)` | `comptime T: type` | |
| a function | `func f(...)` | `comptime before: (T, T) -> bool` | |
| a number | `def n = 64` | `comptime n: u32`, as in `[n]T` | |
| a type computed from types and numbers | a generic type, `func Vec(comptime T: type) -> type => ...`, applied as `Vec(u32)` | | a body of several statements, conditions |
| a bool | `def debug = false`, tested by an `if` | | `comptime ok: bool` |
| a value computed from values | `def bytes = n * 8` | | `comptime expr`, and tables computed by a function, `data crc = comptime fill_crc` ([15.2](#152-comptime-evaluation)) |

A call with comptime arguments is evaluated as far as its comptime parameters go: an application of a generic type completely (the result is a type, and nothing is left for run time), a call of a generic function partially (the result is a function specialised to those arguments, and what is left for run time is a call of it with the other arguments).

Nothing else runs at compile time: the compiler executes no function body. What it evaluates are constant expressions, in a `def`'s value, a length, a range bound and a value argument: numbers, `def`s, value parameters, `sizeof` of a type, the `.len` of a `*[N]T`, and operators on these ([Comptime Literal Promotion](#comptime-literal-promotion)). An `if` on a constant keeps both of its branches, which are checked and compiled as any `if`'s.

---

## 9. Memory Model

A program keeps its values in two places. **Registers** are the wasm values of a function, its parameters, results and locals, and the globals of the module: every variable, parameter, result and global is held there, a value of several parts in several registers ([9.3](#93-wasm-type-mapping)). **Memory** is the module's one linear memory: bytes at 32-bit addresses from 0, in pages of 64 KiB ([7.3](#73-memory-declarations)). A value is in memory only where the program puts it: `data` declarations, strings, and literals written with `&` or `mut` are laid out there when the program is compiled, and a store through a pointer writes there when it runs.

The language allocates nothing at run time. There is no heap, no garbage collector and no stack in memory: a function's variables are wasm locals, and calls use the engine's own call stack. The memory from the end of the data up ([9.0](#90-data-layout)) is the program's to use as it likes; [`lib/stack.ents`](../lib/stack.ents) is a bump allocator over a `data` buffer, and the containers of `lib/` allocate from it.

### 9.0 Data Layout

Data is laid out from address 8 up. Address 0 is null, the none of a `?*T`, so no data is there, and data placed with `@` is refused there ([3.2](#32-data-declarations-data)); the compiler leaves the bytes 0 to 7 to data placed at 4, so a pointer to data it places is never 0 and keeps 8-byte alignment. The compiler chooses the order so that bytes can be shared. First come the terminated arrays (`*[!]T`) of every module. Then comes the rest: the data of a module that another imports before the one that imports it, and within a module its `data` and its globals in the order they are written, each global with the literals whose address it holds (`global name = "abc"`, `global g = &[1:u32, 2]`), then the literals its code lays out. A program does not depend on that order: it takes an address from the name of the data (`buf as u32`) and never writes one as a number.

Each entry starts at a multiple of the alignment of what it holds, up to 8 bytes ([9.6](#96-structs-and-slices-in-memory)): an array of `u32`s at a multiple of 4, of `u64`s, `f64`s or wider numbers at a multiple of 8, of pointers or slices at a multiple of 4, a string anywhere. The bytes skipped before an entry stay zero. A literal cell (`&[x, 0]`, `&Point(1, 2)`) starts aligned the same way, and so does an allocation: `alloc` of `lib/stack.ents` gives a multiple of 8 ([13.4](#134-stack-a-bump-allocator)). Inside an entry nothing is padded but an `extern` struct ([C Layout](#c-layout-extern)): a field of a packed struct starts where the one before it ends, so a `u32` there may lie at an odd address. A wasm load or store takes any address, so that is never an error, though some engines are slower at an unaligned one; a pointer to an `extern` struct is checked for alignment where it is given to an imported function ([C Layout](#c-layout-extern)). A constant literal shares bytes with another (below) only where they lie at a multiple of its alignment.

A literal laid out in memory takes one place in the data for each place it is written in the source:

- Constant bytes are shared. Equal constant literals are one address (`"abc"` written in two functions), and a constant literal whose bytes already lie inside an earlier constant entry is given the address of that part: `data b = "bc"` after `data a = "abc"` is `a`'s address plus 1. A `mut` literal and mutable `data` always have bytes of their own ([3.2](#32-data-declarations-data)).
- A literal with a part known only at run time, `sum([x, 5, 6])`, is laid out once, with its constant parts. Each time the expression runs, the run-time parts are stored into that place, so a pointer kept from an earlier run sees the values of the latest.
- Bytes that are zero cost nothing in the module: memory starts zeroed, so a data segment stops at the last byte that is not zero, and `data buf = mut [0:u8; 65536]` adds no bytes to the `.wasm` file. The zeros still hold their place: the data after them lies where it would. Laying out zeros takes the compiler no time or memory, however many there are (`mut [0:u8; 2147483648]`).
- All the data has to fit in the 4 GiB a wasm memory can hold, and the bytes in the module in 1 GiB: more is an error ([2.12](#212-limits)). A repeat costs the compiler what its one value does until its bytes are written, and what is more than a limit by itself, or with the writable data, is not written. Constant data that is over only together with other constant data is found as it is written, since bytes of it that are equal are shared.

Memory has no read-only part. Const data is const in the type system: nothing writes through a const pointer, but a cast to a `*mut` pointer does (`text as *mut [3]u8`), and every literal that shares those bytes then reads what was written.

The test build ([12. Tests](#12-tests)) lays out more than the program: after all of the program's data come the `data` blocks declared in tests and the literals that tests lay out, and the data of a module that only tests import (an import in a test is part of the program only when the tests are built, [7.1](#71-imports)). The modules are laid out in the order the program has them, a test's import of one of them changing nothing. The data of an instance of a generic that only tests, or modules only tests import, ask for comes after the program's too. A constant literal of a test still shares bytes with the program's, as any constant literal does: `"abc"` in a test is the address of the program's `data text = "abc"`, and reads what a write through `text as *mut [3]u8` left there. The program's data keeps its addresses: what a test, or a module that only tests import, places with `@` on bytes of it is refused (`cannot place scratch at 8: it overlaps buf, at 8 to 12, in main.ents, and the program's data keeps its addresses`).

<!-- spec:begin compile -->

```ents
data greeting = "Hello"
data pair = [7:u32, 8, 9]
data wide = [5:u64]
data tag: *[!]u8 = "ok"
data lo = "llo"

test "data is laid out from address 8, one entry after another, each aligned" {
  assert tag as u32 == 8            // a *[!]T first: "ok" and its zero byte
  assert greeting as u32 == 11
  assert pair as u32 == 16          // right after the 5 bytes of greeting, a multiple of 4
  assert pair[1] == 8
  assert wide as u32 == 32          // pair ends at 28: the next multiple of 8
  assert lo as u32 == 13            // the last three bytes of "Hello"
}
```

<!-- spec:end -->

A pointer compares only with a pointer of its type ([4.3](#43-comparison-operators)), so the test compares the addresses as numbers.

### 9.1 Registers and Memory

Where a value lives follows from how it is declared:

| Declaration | Lives in | As |
|-------------|----------|----|
| `let n: i32` | registers | one wasm local |
| `let p: Point`, with `type Point = (x: f32, y: f32)` | registers | one local per field: `p.x` is `(local.get $p_x)` |
| `let v: [4]u32` | registers | one local per element |
| `let w: u128` | registers | two `i64` locals |
| `let s: []u8` | registers | two `i32` locals, the address and the length |
| `let q: ?*u8`, `let o: ?[]u8` | registers | `q` as one `i32` local, 0 for none; `o` as the slice, address 0 for none |
| `let ptr: *[64]u8 = buffer` | registers | one `i32` local holding an address: nothing is allocated |
| `global g: i32 = 0` | registers | one wasm global, or one per register for a value of several |
| `data buffer = mut [0:u8; 64]` | memory | 64 bytes laid out at compile time; `buffer` is their address, a constant `*mut [64]u8` |
| a literal written `&` or `mut`, and a string: `sum(&[1, 2, 3])`, `log("hi")` | memory | laid out as data is ([9.0](#90-data-layout)) |
| `&5`, or `&(1.0, 2.0)` where a `*Point` is wanted | memory | a cell of its own, which can be written ([4.7](#element-addresses-and-writes)) |

A variable is never in memory, so it has no address: `&x` of a variable is an error, and a fixed array held in a variable is indexed only by a constant ([2.4](#24-fixed-arrays-value-type)). A `def` is no storage at all: its value is put where its name is written ([3.1](#31-definitions-def)), and an array or a string is laid out with `data` instead (`def cannot contain array/string literals — use 'data table = ...' instead`).

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

data buffer = mut [0:u8; 64]            // 64 bytes of memory: buffer is a *mut [64]u8

func demo() -> f32 {
  let p = Point(1.0, 2.0)               // two f32 locals
  let ptr: *mut [64]u8 = buffer         // one i32 local, the address of buffer
  ptr[0] = 9                            // a store into memory
  return p.x + ptr[0] to f32            // a local read, and a load
}

test "registers and memory" {
  assert demo() == 10.0
  assert buffer[0] == 9
}
```

```ents
func address(x: i32) -> *i32 => &x
```

```errors
'x' has no address: a variable is held in registers
```

<!-- spec:end -->

### 9.2 By-Value vs By-Reference Passing

Every argument and result is passed by value. A struct, a tuple or a fixed array goes as its parts, one wasm parameter or result each, in order ([9.3](#93-wasm-type-mapping)); the function gets a copy, and assigning to its parameter changes nothing for the caller. A pointer or a slice is passed the same way, as its address (and length): what is copied is the address, and the memory it points to is shared, so a write through it is seen by the caller.

A function that changes a struct of its caller's takes a pointer to it, and the struct then has to be in memory: `data`, an element of an array in memory, or a field of a struct a pointer points to. A pointer is no struct, and `ptr.*` loads the copy where a value is wanted:

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

data spot: *mut Point = mut (3.0, 4.0)       // a *mut Point

func length(p: Point) -> f32 => sqrt(p.x * p.x + p.y * p.y)   // two f32 parameters

func moved(p: Point) -> Point {
  p.x += 1.0                            // the caller's value does not change
  return p
}

func reset(p: *mut Point) {             // one i32 parameter
  p.x = 0.0                             // writes the caller's memory
  p.y = 0.0
}

test "values are copied, memory is shared" {
  let p = Point(3.0, 4.0)
  assert moved(p).x == 4.0
  assert p.x == 3.0
  assert length(spot.*) == 5.0
  reset(spot)
  assert spot.x == 0.0
}
```

A struct passed by value is its fields: to the host and in the `.wasm` file, `length` is the same function as one written with two `f32` parameters.

```ents
type Point = (x: f32, y: f32)

export func length(p: Point) -> f32 => sqrt(p.x * p.x + p.y * p.y)
```

```ents same-wasm
export func length(x: f32, y: f32) -> f32 => sqrt(x * x + y * y)
```

```ents
type Point = (x: f32, y: f32)

func length(p: Point) -> f32 => sqrt(p.x * p.x + p.y * p.y)
func reset(p: *mut Point) { p.* = Point(0.0, 0.0) }

func of(ptr: *Point) -> f32 => length(ptr)
func clear() {
  let p = Point(3.0, 4.0)
  reset(&p)
}
```

```errors
argument 1: cannot assign *Point to Point
'p' has no address: a variable is held in registers
```

<!-- spec:end -->

#### Structural Coercion

A struct, tuple or fixed array value that already exists is never converted (type-system.md §5.2): it is a value of its own type, field for field, and a field declared with a type keeps it. A `(x: i8, y: i8)` is no `(x: i32, y: i32)`, though each field is an `i32` in wasm either way, and a `[3]u8` is no `[3]u32` (`cannot convert (x: i8, y: i8) to BigPoint implicitly: convert its fields`): the program builds the new value from the fields, `BigPoint(p.x, p.y)` or `[v[0], v[1], v[2]]`, and each field converts there. Nor does a field that is a pointer drop its `mut`: a `(p: *mut u8)` is no `(p: *u8)`. A field that does not convert at all is the plain error (`cannot assign (x: u32, y: u32) to BigPoint`). A tuple without names is not a struct with names, and a struct with the same names in another order is none either: only a literal gives its fields by name ([2.8](#struct-constructors)).

A literal is different: its elements convert one by one, as any value meets a declared type, by name where it names them. So `(x: n, y: n)` with `n: i32` is a `Wide`, and `(y: 2, x: 1)` is a `BigPoint` with an `x` of 1.

Names drop: a struct is the unnamed tuple of the same parts wherever one is wanted, as a pattern by position takes it apart. A `(dx: i32, dy: i32)` is a `(i32, i32)` as a variable's value, an argument, a returned value, a part of a pattern being assigned and an operand of `as`, and where it meets a `(i32, i32)` as the other branch of an `if`, the two meet as the unnamed tuple. They drop in the elements of an array held by value as in the fields of a struct: a `[2](dx: i32, dy: i32)` is a `[2](i32, i32)`. Its parts stay as they are: `p as (i32, i32)` with `p: (x: i8, y: i8)` is refused, as converting the parts is no dropping of names (write `(p.x, p.y)`). Names drop for values only, never in memory: through a pointer, a slice or a many-pointer nothing converts (above), so a `[]Pt` is no `[](i32, i32)`, a `*Pt` no `*(i32, i32)`, and a range of `(i32, i32)`s copies no `[]Pt`. A tuple literal is no value of an unnamed tuple type either: it takes a struct's fields by position, so `if c { mk(a) } else { (a, a) }` is a `Pt`, also with typed parts, `(5:i32, 6:i32)`. Names are never added: a `(i32, i32)` is no `(dx: i32, dy: i32)`, and two structs of other names stay apart (`(a: i32, b: i32)` is no `(dx: i32, dy: i32)`). The registers are the same, so nothing is emitted.

<!-- spec:begin compile -->

```ents
type Step = (dx: i32, dy: i32)

func step(k: u32) -> Step => if k == 0 { Step(1, 0) } else { Step(0, 1) }
func pair(c: bool) -> (i32, i32) => if c { step(0) } else { (5, 6) }
func joined(c: bool) -> i32 => (if c { step(1) } else { (5:i32, 6:i32) }).dy   // a literal takes Step's names
func sum(t: (i32, i32)) -> i32 => t.0 + t.1
func rows(v: [2]Step) -> i32 {
  let w: [2](i32, i32) = v
  return w[1].1 + (v as [2](i32, i32))[0].0
}

test "a struct passes for the unnamed tuple of its parts" {
  assert rows([step(0), step(1)]) == 2
  let t: (i32, i32) = step(1)
  assert t.1 == 1
  assert sum(step(0)) == 1
  assert (step(0) as (i32, i32)).0 == 1
  assert pair(true).0 == 1 && pair(false).1 == 6
  assert joined(true) == 1 && joined(false) == 6
}
```

```ents
type Step = (dx: i32, dy: i32)
type Edge = (a: i32, b: i32)

func f(t: (i32, i32)) -> Step => t
func g(e: Edge) -> Step => e
func h(p: (x: i8, y: i8)) -> (i32, i32) => p as (i32, i32)
func k(s: []Step) -> [](i32, i32) => s
```

```errors
cannot assign (i32, i32) to Step
cannot assign Edge to Step
cannot cast (x: i8, y: i8) to (i32, i32)
cannot assign []Step to [](i32, i32)
```

<!-- spec:end -->

Through a pointer nothing converts: memory is read as the type the pointer gives it, so a pointer converts only to a pointer to the same type (names, field types and order; or the const form of a `*mut`), and a `*(x: i8, y: i8)`, 2 bytes, is no `*BigPoint`, 8 bytes.

<!-- spec:begin compile -->

```ents
type BigPoint = (x: i32, y: i32)
type Wide = (x: i64, y: i64)

func scale(p: BigPoint, k: i32) -> BigPoint => BigPoint(p.x * k, p.y * k)
func sum(w: Wide) -> i64 => w.x + w.y

test "a struct value is built anew to change its fields' types" {
  let small = (x: -10:i8, y: 20:i8)
  assert scale(BigPoint(small.x, small.y), 2).x == -20   // each field widens
  let p = BigPoint(1, 2)
  assert sum(Wide(p.x, p.y)) == 3       // i32 to i64: convert the fields
  let n: i32 = 4
  assert sum((x: n, y: n)) == 8         // a literal converts element by element
  assert scale((y: 2, x: 1), 1).x == 1  // and by name
}
```

```ents
type BigPoint = (x: i32, y: i32)
type Wide = (x: i64, y: i64)

func sum(w: Wide) -> i64 => w.x + w.y
func scale(p: BigPoint) -> i32 => p.x
func first(p: *BigPoint) -> i32 => p.x

func a(p: BigPoint) -> i64 => sum(p)
func b(q: (x: u32, y: u32)) -> BigPoint => q
func c(q: (i32, i32)) -> BigPoint => q
func d(q: *(x: i8, y: i8)) -> i32 => first(q)
func e(q: (x: i8, y: i8)) -> i32 => scale(q)
func f(v: [3]u8) -> [3]u32 => v
```

```errors
argument 1: cannot convert BigPoint to Wide implicitly: convert its fields
cannot assign (x: u32, y: u32) to BigPoint
cannot assign (i32, i32) to BigPoint
argument 1: cannot assign *(x: i8, y: i8) to *BigPoint
argument 1: cannot convert (x: i8, y: i8) to BigPoint implicitly: convert its fields
cannot convert [3]u8 to [3]u32 implicitly: convert its fields
```

<!-- spec:end -->

### 9.3 WASM Type Mapping

Each type is held in registers as these wasm values:

| Encantis | WASM |
|----------|------|
| `i8`, `i16`, `i32`, `u8`, `u16`, `u32` | `i32` |
| `bool` | `i32`: 0 or 1 |
| `i64`, `u64` | `i64` |
| `u128` | two `i64`, least significant first |
| `u256` | four `i64`, least significant first |
| `u512` | eight `i64`, least significant first |
| `f32` | `f32` |
| `f64` | `f64` |
| a ranged integer, `u32#N` | its base type: the range is checked at compile time and nothing of it is left |
| `*T`, `*[N]T`, `*[!]T`, `*[N][M]T`, `[*]T` | `i32`: the address |
| `[]T` | `i32 i32`: the address, then the length |
| `?*T`, `?[*]T` | `i32`, 0 for none |
| `?[]T` | `i32 i32`, as a slice, the address 0 for none |
| a struct or tuple, `(a: T1, b: T2, ...)` | the values of each field, in order |
| a fixed array `[N]T` held by value | the values of each element, in order |
| an enum, `enum Color { ... }` | `i32`, its tag, then its slots ([Stack Representation](#stack-representation)) |
| `()` | nothing |

A value of several wasm values is that many parameters, results, locals or globals, in that order: a parameter `p: Point` is two `f32` parameters, a `[]u8` result is two `i32` results. Their names in the WAT text are the compiler's; to the host only the order counts ([7.2](#72-exports)).

An integer narrower than 32 bits lives in an `i32`, and a variable (a local, a parameter, a global, a field held in registers) holds it as the number it is: a `u8` or a `u16` zero-extended, an `i8` or an `i16` sign-extended, and a `bool` is 0 or 1. So widening one of these to a wider one up to 32 bits costs nothing ([11.1](#111-widening-instructions-implicit)). Within an expression, an intermediate value may hold stale high bits, which are normalized (masked with `i32.and`, or sign-extended with `i32.extend8_s` or `i32.extend16_s`) only where they are read; the results are the same as if every operation were normalized. The low bits of `+`, `-`, `*`, `&`, `|`, `^`, `<<`, negation, `~` and a cast to a type as narrow or narrower depend only on their operands' low bits, so these take their operands as they are: `a + b + c` on `u8` values is `(i32.and (i32.add (i32.add a b) c) (i32.const 255))`, and `a * b - c` on `i8` values is `(i32.extend8_s (i32.sub (i32.mul a b) c))`. Everything else reads a normalized value: a comparison, `/`, `%`, `>>`, a rotation, a widening or a cast to a wider type or to a float, a builtin (`min`, `max`, `abs`, `clz`, `ctz`, `popcnt`, ...), an address, index or length, and a value that is kept: given to a variable, an argument, a result, a global or a register of a struct or tuple. A shift's count is read as it is where the shift is one wasm instruction on an `i32` or `i64`, which reads only the count's low 5 or 6 bits; a shift of a wide integer, and a `>>` by a literal count of 32 or more, read the whole count, normalized (a `u512` shifted by `n + 1` with `n: u8` of 255 shifts by 0). A store to memory takes the value as it is, as `i32.store8` and `i32.store16` keep only its low bits. A comparison's result is 0 or 1, and `%`, `>>`, an unsigned `/`, and `&`, `|` or `^` of normalized values are in range already, so these are not normalized again. A value an exported function receives is taken as the host gives it, unchecked: the host passes a value its parameter's type holds.

### 9.4 Slice Construction

A slice is an address and a length. Most slices are made without writing either:

- a pointer to an array is a slice of its whole length wherever a slice is wanted ([9.5](#95-array-type-conversions));
- a range takes part of an array, a slice or a many-pointer: `buf[2..6]`, `s[i..] ?? ""`, `p[0..n]` ([4.8](#48-slicerange-syntax)). A many-pointer has no length, so its range is how a length is given to it.

A pair `(ptr, len)` where a slice is wanted is that slice, for an address and a length that come from elsewhere: a header in memory, the host, arithmetic. The first part is a many-pointer to the slice's elements, as writable as the slice (`slice pointer: cannot assign [*]i32 to [*]mut i32`); a pointer to one value is not one (`slice pointer: cannot assign *i32 to [*]i32`: cast it, `q as [*]i32`). The length is a `u32` (`slice length: cannot assign u64 to u32`). Nothing else is a slice: no other tuple, a single value in parentheses (which is that value), and a many-pointer alone, which has no length.

**Whoever states a length vouches for it.** A range of a many-pointer, a pair, an assignment to `.len`, a slice in memory that a cast pointer points to and one the host wrote there each have a length the compiler can't see, and nothing checks it: the program says that the memory from `ptr` on holds that many elements. Every index and range of the slice is then checked against that length, and a wrong one reads or writes past the array. That the elements take less than 2^32 bytes, as everything in a 32-bit memory does, is part of what is vouched for. Nothing tests the bytes of a slice whose stated length is larger, and what a fill or a copy of it does depends on how it is made ([Filling and Copying](#filling-and-copying)). Every copy, and a fill that is one `memory.fill`, moves its bytes modulo 2^32: `d[..] = 0` on a `[]mut u32` of length 2^30 + 1 writes 4 bytes, fewer than the slice claims and never outside of it. A fill with any other value, `d[..] = 7`, is a loop that stores each element: it writes from the start of the slice to the end of memory, and traps there. In a memory of the whole 4 GiB nothing lies past the end to trap at: the address wraps to 0, and the loop writes on from there, below the slice too. Every other slice has the length of memory that is there: a `*[N]T`, a literal, a range checked or proven to fit, a view, `cstr(z)`, and a slice the host passes or returns, which is checked where it comes in ([What the host sees](#what-the-host-sees)).

<!-- spec:begin compile -->

```ents
data buffer = mut [0:u8; 16]

func whole() -> []u8 => buffer                          // *mut [16]u8 to []u8
func middle() -> []mut u8 => buffer[4..12]              // a range, proven at compile time
func first(p: [*]u8, n: u32) -> []u8 => p[0..n]         // a many-pointer is given a length
func at(addr: u32, n: u32) -> []u8 => (addr as [*]u8, n)  // an address and a length from elsewhere

test "slices" {
  assert whole().len == 16
  assert middle().len == 8
  assert first(buffer, 3).len == 3
  let s = at(buffer as u32 + 2, 5)
  assert s.ptr as u32 == buffer as u32 + 2
  assert s.len == 5
}
```

```ents
func f(p: [*]i32, q: *i32, n: u64) {
  let a: []mut i32 = (p, 2)
  let b: []u8 = (p, 2)
  let c: []i32 = (p, n)
  let d: []i32 = (q, 2)
  let e: []i32 = p
  let g: []i32 = (1, 2, 3)
}
```

```errors
slice pointer: cannot assign [*]i32 to [*]mut i32
slice pointer: cannot assign [*]i32 to [*]u8
slice length: cannot assign u64 to u32
slice pointer: cannot assign *i32 to [*]i32
cannot assign [*]i32 to []i32
cannot assign (int(1), int(2), int(3)) to []i32
```

<!-- spec:end -->

### 9.5 Array Type Conversions

| From | To | How |
|------|----|-----|
| `*[N]T` | `[]T` | implicit: a slice of length N |
| `*[N]T` | `[*]T` | implicit, or `p.ptr` |
| `*mut [N]T`, `[]mut T`, `[*]mut T` | the same without `mut` | implicit |
| `[]T` | `[*]T` | `s.ptr` |
| `[]T` | `u32` | `s.len` |
| `*[!]T` | `[*]T` | implicit, or `z.ptr` |
| `*[!]T` | `[]T` | `cstr(z)`: the length is scanned for |
| `[*]T` and a length | `[]T` | `p[0..n]`, or the pair `(p, n)` ([9.4](#94-slice-construction)) |
| `[*]T` | `[]T` | error: it has no length (`cannot assign [*]u8 to []u8`) |
| `*T` | `[*]T` | a cast, `q as [*]T` |
| a pointer or slice of `T` | one of another element `U` | error, also where `T` widens to `U`: the elements would have to be laid out alike ([9.2](#structural-coercion)) |
| a pointer | another pointer type, `u32` or `i32` | a cast ([2.10](#explicit-casts)) |

Every implicit conversion, of these and of other types, is listed in [Every Implicit Conversion](#every-implicit-conversion). `*[N]T` to `[]T` is implicit wherever a `[]T` is expected: an argument, an initializer or an assignment, a returned value or an expression body, a branch of an `if`, and a field of a struct or tuple literal. Pointers to arrays of different lengths written as the elements of one array or tuple literal that has no type written are slices of their own lengths, also where such a literal is each branch of an `if` (`if c { [three, four] } else { [four, three] }` is a `[2][]i32`): with `three: *[3]i32` and `four: *[4]i32`, `let both = [three, four]` is a `[2][]i32` (and so is `global both` or `data both` of it), as `["ab", "cde"]` is a `[2][]u8`, `[[three, three], [four, four]]` is a `[2][2][]i32` and `[(three, 1), (four, 2)]` is a `[2]([]i32, i32)`. Fresh addressed rows agree on their element type before they become slices. For example, `[&[1], &[2, 3]]` is a `[2][]i32`, and `[&[1], &[2:i64, 3]]` is a `[2][]i64`. Rows written out with no type have to be of one length: `let rows = [[1, 2], [3, 4, 5]]` is an error (`rows of different lengths: ...`), and `data rows: *[2][]i32 = [[1, 2], [3, 4, 5]]` lays them out as slices of their own lengths. A struct or tuple that is already a value is not converted as a whole, as no struct is (`cannot convert (s: *[3]u8, n: u32) to Holder implicitly: convert its fields`): build the struct from its fields, `Holder(t.s, t.n)`, and each field converts.

An `if` whose branches are themselves pointers of different lengths is no such literal, and with no type given its branches have no one type: `let s = if c { "ab" } else { "abc" }` is `branches have different types: *[2]u8 and *[3]u8`, and so is `[if c { three } else { four }]`. Inside a literal at the end of each branch they are slices, as elsewhere in one: `if c { ("ab", 1) } else { ("abc", 2) }` is a `([]u8, i32)`. A cast does not help (`"ab" as []u8` is `cannot cast *[2]u8 to []u8`): give the type where the value is used, `let s: []u8 = if c { "ab" } else { "abc" }`, or a function's result, as `label` below.

<!-- spec:begin compile -->

```ents
type Holder = (s: []u8, n: u32)

data three = [1, 2, 3]
data four = [4, 5, 6, 7]
data rows: *[2][]i32 = [[1, 2], [3, 4, 5]]

func total(xs: []i32) -> (sum: i32) {
  sum = 0
  for x in xs { sum += x }
}

func lengths() -> u32 {
  let both = [three, four]              // a [2][]i32
  return both[0].len + both[1].len
}

func hold(t: (s: *[3]u8, n: u32)) -> Holder => Holder(t.s, t.n)

func label(big: bool) -> []u8 => if big { "large" } else { "small!" }

test "a pointer to an array is a slice of its length" {
  assert total(three) == 6
  assert lengths() == 7
  assert label(false).len == 6
  assert rows[1].len == 3
  assert hold(("abc", 3)).s.len == 3
}
```

```ents
type Holder = (s: []u8, n: u32)

func hold(t: (s: *[3]u8, n: u32)) -> Holder => t
func widen(s: []u8) -> []u16 => s
func row() -> u32 {
  let rows = [[1, 2], [3, 4, 5]]
  return 0
}
func pick(c: bool) -> u32 {
  let s = if c { "ab" } else { "abc" }
  return s.len
}
```

```errors
cannot convert (s: *[3]u8, n: u32) to Holder implicitly: convert its fields
cannot assign []u8 to []u16
rows of different lengths
branches have different types: *[2]u8 and *[3]u8
```

<!-- spec:end -->

### 9.6 Structs and Slices in Memory

Any value type can be an element of an array or the target of a pointer. In memory a value is its parts one after another, in declaration order, with no padding: the language is byte-oriented. The one exception is a struct declared `extern`, which is laid out as C lays it out ([C Layout](#c-layout-extern)). Where a value starts is another matter: data, literal cells and allocations start at a multiple of its alignment, up to 8 bytes ([9.0](#90-data-layout)). The alignment of a number is its size, of a pointer or a slice 4, of a struct, an array or an enum its widest part's. A number is stored little-endian, as wasm memory is: the `u32` `0x01020304` is the bytes 4, 3, 2, 1 from its address up.

| Type | Bytes in memory |
|------|-----------------|
| `i8`, `u8` | 1 |
| `bool` | 1: 0 or 1 |
| `i16`, `u16` | 2 |
| `i32`, `u32`, `f32` | 4 |
| `i64`, `u64`, `f64` | 8 |
| `u128` ... `u512` | 16 ... 64, as 64-bit limbs, least significant first |
| `*T`, `[*]T`, `*[N]T`, `*[!]T`, `?*T` | 4: the address (0 for none in a `?*T`) |
| `[]T`, `?[]T` | 8: the address, then the length (the address 0 for none in a `?[]T`) |
| `[N]T` | N × `sizeof(T)` |
| `(a: T1, b: T2, ...)` | the sum of its fields; field `b` starts where `a` ends |
| `extern (a: T1, b: T2, ...)` | as C lays it out: each field at a multiple of its alignment, and the size a multiple of the widest field's ([C Layout](#c-layout-extern)) |
| an enum | its tag (1, 2 or 4 bytes by its number of variants), then the largest payload, packed; a smaller one is followed by padding ([Memory Representation](#memory-representation)) |
| `()` | 0 |

`sizeof(T)` is this size ([10.4](#104-sizes)), and it is the stride of `[*]T`, `*[N]T` and `[]T`: element `i` is at `i * sizeof(T)` bytes from the start. A struct inside a struct, or a slice or fixed array inside one, lies in place at its field's offset, and so does a fixed array that is the element of a pointer or slice (`*[N][M]T`, `[][M]T`, `[*][M]T`): each row lies in place, `sizeof([M]T)` bytes after the one before ([Nesting](#nesting)). A table of rows that lie apart is an array of pointers, `*[N]*[M]T`, whose elements are 4 bytes each.

<!-- spec:begin compile -->

```ents
type Lane = (cells: []i32, free: i32)     // 12 bytes: cells.ptr at 0, cells.len at 4, free at 8
type Slot = (d: i32, lane: Lane)          // 16 bytes: d at 0, lane at 4
type Mixed = (a: u8, b: i16, c: u64)      // 11 bytes: a at 0, b at 1, c at 3

data mixed: *Mixed = (1, 0x0203, 4)

test "a struct in memory is its fields, packed" {
  assert sizeof(Lane) == 12
  assert sizeof(Slot) == 16
  assert sizeof(Mixed) == 11
  let bytes = mixed.u8                    // a *[11]u8
  assert bytes[1] == 3                    // b starts right after a, its low byte first
  assert bytes[2] == 2
  assert bytes[3] == 4                    // and c right after b
}
```

<!-- spec:end -->

A value in memory is read and written whole or part by part. Each wasm value of it is one load or store at its offset, so there is nothing to pay for the struct: `list[k] = Spot(a, b, c)` is three stores, and `list[k].di` is one load. A value copied from one place in memory to another takes fewer, or one `memory.copy`: its bytes are moved, not its fields ([11.4](#114-memory-access)).

<!-- spec:begin compile -->

```ents
type Spot = (c: i32, di: i32, room: i32)

data spots: *mut [4]Spot = mut [(0, 0, 0); 4]
data one: *mut Spot = mut (0, 0, 0)

func sum(s: Spot) -> i32 => s.c + s.di + s.room

func demo(list: [*]mut Spot, k: u32, p: *mut Spot, all: []Spot) -> (total: i32) {
  list[k] = Spot(20, 1, 2)          // three stores
  let s = list[k]                   // three loads: s is a copy, in registers
  p.* = s                           // three stores through a pointer to one struct
  p.di += 1                         // one field through the pointer (p.* is implied)
  list[k + 1] = list[k]             // its 12 bytes: an i64 and an i32, loaded and stored
  total = sum(p.*) + sum(list[k])   // loaded, and passed by value
  for spot in all {                 // each element in turn
    total += spot.room
  }
}

test "structs in memory are loaded and stored field by field" {
  assert demo(spots, 1, one, spots) == 24 + 23 + 4
  assert spots[2].c == 20
  assert one.di == 2
}
```

<!-- spec:end -->

The same goes for slices held in memory, at any depth: `lists[k] = make()`, `opts[i].lane.cells.len`, `for x in opts[i].lane.cells { ... }`.

#### C Layout: `extern`

Memory that something else reads in place, a WASI host, JavaScript through a `DataView`, or C compiled to wasm, is laid out as C lays it out. `type Name = extern (fields)` declares a struct with wasm32's C layout: each field starts at the next multiple of its alignment, the struct is aligned to its widest field, and its size is rounded up to that, so each element of an array of it is aligned too. A pointer is 4 bytes, aligned to 4. Any other struct stays packed.

```
type Fdstat = extern (filetype: u8, flags: u16, rights_base: u64, rights_inheriting: u64)
//   filetype at 0, a byte of padding, flags at 2, 4 bytes of padding,
//   rights_base at 8, rights_inheriting at 16: 24 bytes, aligned to 8
```

`extern` is written only before the parentheses of a `type` declaration's body, which it is all of ([2.11](#211-type-names)); a generic type's body and a struct written in place are packed. `extern (u32)` is a struct of one field, not a `u32`. A field of an extern struct has a C layout of its own: a number up to 64 bits or a `bool`, a pointer that is one address (`*T`, `?*T`, `[*]T`, `*[N]T`, `*[!]T`; a `?*T` is C's pointer that may be `NULL`), a slice (an address and a `u32` length, C's `(T *ptr, size_t len)`), also an optional one (`?[]T`, the same two words, the address 0 for none), another extern struct, or a fixed array of these. Anything else is an error where the field is written: `field shape: Shape has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them` for an enum, and the same for a packed struct, or a `u128` and wider.

In registers an extern struct is a struct like any other: its fields, and nothing for its padding. A value converts between it and a packed struct of the same fields, as any struct value does ([Structural Coercion](#structural-coercion)), and a literal of the fields makes one where one is wanted. In memory they are laid out apart, so they are two types: a `*Fdstat` is no pointer to the packed struct of its fields (`cannot assign *Fdstat to *(filetype: u8, ...)`). Its padding is zero in `data` and in a literal cell. Writing the struct may write its padding, as in C: a copy from memory to memory moves it along ([11.4](#114-memory-access)), so nothing should be kept there. Writing a field writes the field only. `sizeof` counts the padding.

<!-- spec:begin compile -->

```ents
type Fdstat = extern (filetype: u8, flags: u16, rights_base: u64, rights_inheriting: u64)
type Packed = (filetype: u8, flags: u16, rights_base: u64, rights_inheriting: u64)
type Tail = extern (a: u64, b: u8)       // 16 bytes: 7 of padding after b
type Ciovec = extern (buf: [*]u8, buf_len: u32)

data stat: *mut Fdstat = mut (2, 3, 4, 5)
data tails: *mut [2]Tail = mut [(1, 2), (3, 4)]

func bump(t: *mut [2]Tail, i: u32#2) -> u8 {
  t[i].b += 1                             // one load and one store, at 16 * i + 8
  return t[i].b
}

test "an extern struct is laid out as C lays it out" {
  assert sizeof(Fdstat) == 24
  assert sizeof(Packed) == 19
  assert sizeof(Tail) == 16
  assert sizeof(Ciovec) == 8
  assert (stat as u32) % 8 == 0           // data starts aligned to its type
  let bytes = stat.u8                     // a *mut [24]u8
  assert bytes[0] == 2 && bytes[1] == 0   // filetype, then a byte of padding
  assert bytes[2] == 3                    // flags at 2
  assert bytes[8] == 4                    // rights_base at 8
  stat.flags = 9
  assert bytes[2] == 9
  let p: Packed = stat.*                  // the same fields, in registers
  assert p.rights_inheriting == 5
  assert bump(tails, 1) == 5
  assert tails.u8[24] == 5                // the second Tail's b
}
```

```ents
enum Shape { Dot, Box(w: u32) }
type Node = extern (v: u32, next: ?*Node, shape: Shape)
```

```errors
field shape: Shape has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them
```

```ents
type Fdstat = extern (filetype: u8, flags: u16)
func f(p: *Fdstat) -> *(filetype: u8, flags: u16) => p
```

```errors
cannot assign *Fdstat to *(filetype: u8, flags: u16)
```

<!-- spec:end -->

**At the host.** Where the program gives an imported function a pointer to an extern struct, or a slice, many-pointer or array pointer of them, by itself or as a part of a struct, array or enum argument (of the variant it holds), the address is checked where it crosses: it is a multiple of the struct's alignment, or the call traps. Every call is checked, however it is reached (a comptime function parameter, a generic of another module): the import is called through a function that checks. A none and an empty slice hold no element, and are not checked. Data and cells of the struct start aligned, and so do the allocations of the standard library (`lib/stack.ents` starts each at a multiple of 8, and the containers of `lib/fixedalloc.ents` put their elements at one). So the check fails only for an address made otherwise: one that lies inside a packed struct, `&box.e` with `box` a `*(tag: u8, e: Fdstat)`, whose fields stay packed, or one computed or cast (`(at + 4) as *Fdstat`). A pointer to anything else is not checked: wasm needs no alignment.

WASI's calls take such structs: `fd_write` reads a list of `ciovec`s, each an address and a length, and `fd_fdstat_get` writes an `fdstat` (`Fdstat` above). [`lib/wasi.ents`](../lib/wasi.ents) wraps `fd_read`, `fd_write` and `proc_exit` once each, with `Iovec` and `Ciovec` as extern structs ([13.2](#132-io-input-and-output-over-wasi)).

#### Fixed Arrays in Place

A fixed array that is a field of a struct in memory lies there in place, its elements one after another at the field's offset. There it has an address, and wherever an index is not a constant it is reached through that address, as the `*[N]T` it is: `p.items[i]` with `p` a `*mut Pool` is `p.items` seen as a `*mut [64]Entity`, indexed. Nothing is loaded but the element, and the rules are a `*[N]T`'s ([4.7](#47-bounds-checked-indexing)): a constant or ranged index is proven and needs no check, any other is resolved with `if let` or `??`, and a write with one goes through the element's address, `&p.items[i]`, a `?*mut Entity`. The pointer is as mutable as the place: through a `*Pool` it is a `*[64]Entity`, and a write is refused as any write through a const pointer is. A loop, a range and `&` reach the array the same way: `for e in p.items`, `p.items[a..b]`, and `&p.items`, which is the `*mut [64]Entity` itself, to pass where a pointer or a slice is wanted. Any other value in memory has its address too: `&p.count` is a `*mut u32`. A constant index picks the element where it lies: `p.items[2].x` is one load at a constant offset. Read whole, with no index, range, loop or `&`, the field is the array's value: `let c = p.items` loads its N elements into registers (`p.items` and `p.*.items` are the same), and a later write to `p.items[0]` does not change `c`. That value is no slice: with `bag.items` a `[3]u32` (below), `sum(bag.items)` for a `[]u32` is `argument 1: cannot assign [3]u32 to []u32`, so pass the place, `sum(&bag.items)`.

An array of fixed arrays lies there nested, row after row (`sizeof([N][M]T)` is `N × M × sizeof(T)`), as it does everywhere ([Nesting](#nesting)): `m.tiles[r][c]` is the byte `r × M + c` from the start of the field, with the row index checked against N and the column against M. `m.tiles[r]` is the row's value, a `[M]T`, whatever the index is, and `&m.tiles[r]` its address, a `*[M]T`, as for any element ([Nesting](#nesting)). Indexed, ranged, looped over, stored to or given to `&`, the row is reached in place, and no more of it is loaded: `m.tiles[r][2]`, `m.tiles[r][..] = src`, `for t in m.tiles[r]`, `m.tiles[r] = m.tiles[0]`, `&m.tiles[r]`. Read whole, it is loaded into registers, so with `sum(s: []u8)`, `sum(m.tiles[r])` is `argument 1: cannot assign [4]u8 to []u8: write &m.tiles[r] for its address`. The same goes for a loop: `for row in m.tiles` copies each row, and `for &row in m.tiles` gives its address, to loop over or index at run time.

A variable that is given a struct or an array out of memory, `let row = m.tiles[r]`, `if let e = pool.items[i]` or the variable of a loop, is a copy of it, and writing a part of it, `row[0] = 9`, changes the copy only. To change what is in memory, take its address: `let row = &m.tiles[r]`, `if let e = &pool.items[i]`, `for &row in m.tiles`. Where every use of such a variable writes a part of it, so that nothing reads what was written, the compiler warns: `'row' is a copy of m.tiles[r], and what is written to it is never read: to change it in memory, write let row = &m.tiles[r]`:

<!-- spec:begin compile -->

```ents
type Map = (cols: u32, tiles: [3][4]u8)

data map: *mut Map = mut (4, [[0; 4]; 3])

func lose(r: u32#3) {
  let row = map.tiles[r]
  row[0] = 9                    // of the copy, which nothing reads
}
func write(r: u32#3) {
  let row = &map.tiles[r]
  row[0] = 9                    // of the row in the map
}
func raised(r: u32#3) -> [4]u8 {
  let row = map.tiles[r]
  row[0] = 9                    // of the copy, which is what is wanted
  return row
}

test "a copy is written, and the map is not" {
  lose(1)
  assert raised(1)[0] == 9 && map.tiles[1][0] == 0
  write(1)
  assert map.tiles[1][0] == 9
}
```

```warnings
'row' is a copy of map.tiles[r], and what is written to it is never read: to change it in memory, write let row = &map.tiles[r]
```

<!-- spec:end -->

Only a value in memory has an address. A struct in a variable, a parameter or a call's result is held in registers ([9.2](#92-by-value-vs-by-reference-passing)), and so is each field of it: indexing its array at run time is an error, as for any fixed array in registers, and so is `&` of it.

<!-- spec:begin compile -->

```ents
type Entity = (x: i32, y: i32, alive: bool)
type Pool = (count: u32, items: [64]Entity)
type Map = (cols: u32, tiles: [3][4]u8)

data pool: *mut Pool = mut (0, [(0, 0, false); 64])
data map: *mut Map = mut (4, [[0; 4]; 3])

// The next free slot, or none when the pool is full.
func spawn(x: i32, y: i32) -> ?*mut Entity {
  if let e = &pool.items[pool.count] {
    e.* = Entity(x, y, true)
    pool.count += 1
    return e
  }
  return none
}

func x_of(i: u32) -> i32 => (pool.items[i] ?? Entity(-1, -1, false)).x
func move(k: u32#64, dx: i32) { pool.items[k].x += dx }

func alive() -> (living: u32) {
  living = 0
  for e in pool.items {
    if e.alive { living += 1 }
  }
}

func all() -> *mut [64]Entity => &pool.items
func count_cell() -> *mut u32 => &pool.count
func set_tile(r: u32#3, c: u32#4, v: u8) { map.tiles[r][c] = v }
func sum(s: []u8) -> (total: u32) {
  total = 0
  for x in s { total += x }
}
func row_sum(r: u32#3) -> u32 => sum(&map.tiles[r])  // a row is passed by its address
func swap_rows(a: u32#3, b: u32#3) {
  let row = map.tiles[a]                              // a copy, in registers
  map.tiles[a] = map.tiles[b]                         // from one place to the other
  map.tiles[b] = row
}

test "an array field in memory is indexed there" {
  assert spawn(3, 4) != none
  assert spawn(5, 6) != none
  move(1, 10)
  assert x_of(1) == 15
  assert x_of(99) == -1
  assert alive() == 2
  assert all()[0].y == 4
  set_tile(2, 3, 9)
  assert map.tiles[2][3] == 9
  assert row_sum(2) == 9
  swap_rows(0, 2)
  assert row_sum(0) == 9 && row_sum(2) == 0
  for &row in map.tiles { row[0] += 1 }               // each row where it lies
  assert sum(&map.tiles[0]) == 10 && map.tiles[2][0] == 1
  let copy = map.tiles[2]
  copy[0] = 9                                         // the copy changes, the map does not
  assert copy[0] == 9 && map.tiles[2][0] == 1
  for _ in 70 { spawn(1, 1) }
  assert pool.count == 64
  let n = count_cell()
  n.* = 0
  assert spawn(7, 7) != none
  assert x_of(0) == 7
}
```

Read whole, the field is a copy in registers; `&` gives its place:

```ents
type Bag = (count: u32, items: [3]u32)

data bag: *mut Bag = mut (0, [1, 2, 3])
data src = [7:u32, 8, 9]

func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}

test "a whole array field is its value; & is its place" {
  let c = bag.items                // a [3]u32: three loads into registers
  bag.items[0] = 10
  assert c[0] == 1
  assert sum(&bag.items) == 15     // the *mut [3]u32 where it lies
  bag.items[..] = src              // one memory.copy
  assert bag.items[2] == 9
}
```

An index costs what it does on the `*[N]T` written out by hand:

```ents
type Cell = (x: i32, live: bool)
type Pool = (n: u32, cells: [8]Cell)

export func x_of(p: *Pool, k: u32#8) -> i32 => p.cells[k].x
```

```ents same-wasm
type Cell = (x: i32, live: bool)
type Pool = (n: u32, cells: [8]Cell)

export func x_of(p: *Pool, k: u32#8) -> i32 => (((p as u32) + 4) as *[8]Cell)[k].x
```

The array's place decides, not its type:

```ents
type Cell = (x: i32, live: bool)
type Pool = (n: u32, cells: [8]Cell)

func a(p: *Pool, k: u32#8) { p.cells[k].x = 1 }
func b(v: Pool, i: u32) -> i32 => v.cells[i].x
func c(p: *mut Pool, i: u32) { p.cells[i].x = 3 }
func d(v: Pool) -> *[8]Cell => &v.cells
```

```errors
cannot write through const pointer
dynamic index on value type [8]Cell
writing to an element needs an index known to be in range
'v.cells' has no address: it is part of 'v', a variable held in registers
```

<!-- spec:end -->

### 9.7 Traps

A trap stops the program where it is. The statement `unreachable` traps immediately and compiles to the WebAssembly instruction of that name. An existing declaration of the name takes precedence: after `let unreachable = 5`, `unreachable` is that variable, which neither traps nor ends a path for definite assignment ([3.3](#33-variables)). The call that the host made into the module ends at once with an error (a `WebAssembly.RuntimeError` in JavaScript); nothing more of the module runs for it, not even a deferred call ([5.3](#53-control-statements)), and nothing in the language catches it. What the call wrote to memory and to globals before the trap stays written, so a host that calls the module again after a trap finds it as the trap left it.

These trap:

| What | When |
|------|------|
| integer `/` and `%` by zero | `a / b` or `a % b` with `b` zero: signed or unsigned, any width |
| signed `/` that overflows | the most negative value divided by -1, `-2147483648 / -1` (its `%` is 0, no trap) |
| a float cast to an integer that cannot hold it | `x to i32` with `x` NaN, infinite or out of the range of the 32- or 64-bit integer it is truncated to: `(1.0e30:f64) to i32`, `(-1.0:f32) to u8` (a narrower type is truncated to 32 bits first, then masked, so `(300.0:f32) to u8` is 44) |
| a load or a store past the end of memory | a many-pointer indexed far past its data, a pointer cast from a number, a `*[!]T` length scan or element loop that finds no terminator before the end, an element loop over a slice or `*[N]T` that reaches past the end, at the first element past it (one whose element is `_` loads none) ([Elements](#elements)). In a memory of the whole 4 GiB (65536 pages) these scans and loops go on from the last address to 0 instead |
| a range fill or a range copy that does not fit | a range assigned to or copied from whose bounds are not `start <= end <= len`, or a copy whose two lengths differ, checked before anything is written; through a many-pointer, past the end of memory ([Filling and Copying](#filling-and-copying)) |
| an `if let` chain with no `else` that names every variant of an enum of more than two, whose value has a tag no variant has (an enum of two tests its tag as a bool: any tag but 0 is its second variant) | [Variant Patterns](#variant-patterns) |
| a plain pointer from the host that is 0, or a pointer or slice from the host that points past the end of memory | where it comes in, an exported function's parameter or an imported function's result: a `*T`, `*[N]T`, `*[!]T` or `[*]T` that is 0, a `*T` or `*[N]T` whose value or values, a `[]T` whose elements (more than 4 GiB − 1 bytes of them too); a `?*T` or `?[]T` is checked so where it is not none ([What the host sees](#what-the-host-sees)) |
| a value from the host that is not of its type, in a module built with `--check-host` | where it comes in, as a pointer is checked: a `u8` or `u16` above its largest value, an `i8` or `i16` that is not its own sign extension, a `bool` that is not 0 or 1, a ranged integer at or above its bound, an enum's tag no variant has, and these in a struct, an array or the payload of the variant held ([What the host sees](#what-the-host-sees)) |
| an `assert` whose condition is false | outside `encantis test` as well |
| a call deeper than the engine's call stack | unbounded recursion |

An imported function can also throw: the host's exception passes through the module's calls in the same way, and nothing of the module runs after it either.

These never trap:

- Integer `+`, `-`, `*`, `<<`, negation and `abs` wrap around in their type: a `u8` variable of 255 plus 1 is 0, and `abs` of the most negative value is that value. (Of constants alone, this is an error when the program is compiled: [4.1](#constants-do-not-wrap).) A shift count known only then is taken modulo the width ([4.2](#42-bitwise-operators)).
- Float arithmetic follows IEEE 754: `1.0 / 0.0` is infinity and `0.0 / 0.0` is NaN.
- A checked index or range that is out of range gives none, which `if let` or `??` resolves ([4.7](#47-bounds-checked-indexing)). A write into an array or a slice needs an index proven in range at compile time, or goes through `&s[i]`, which is checked the same way, so no such write is out of range at run time.
- A load or a store at any address inside memory. Inside the module nothing tests for address 0: no plain pointer the program makes is 0 (a cast of a number that is 0 when it runs, many-pointer arithmetic that reaches 0, the `.ptr` of an empty slice at address 0 and a global read before it is set are the exceptions, and read what lies at 0), and one from the host is checked where it comes in.
- An index into a many-pointer, which is checked against nothing: inside memory it reads or writes whatever is there.

<!-- spec:begin compile -->

```ents
func rem(a: i32, b: i32) -> i32 => a % b
func ratio(a: f64, b: f64) -> f64 => a / b

test "what does not trap" {
  let byte: u8 = 255
  assert byte + 1 == 0                  // wraps in its type
  let low: i8 = -128
  assert abs(low) == -128
  assert rem(-2147483648, -1) == 0
  assert ratio(1.0, 0.0) > 1.0e308      // infinity
  let nan = ratio(0.0, 0.0)
  assert nan != nan
  let big = 300.0
  assert big to u8 == 44
}
```

<!-- spec:end -->

---

## 10. Builtin Functions

Encantis provides built-in functions that map directly to WASM instructions. These are called like regular functions: each operand is evaluated once, in order, and they take positional arguments only (`'min' takes positional arguments`). Like any function, a builtin can be called with its first operand as the receiver, `x.sqrt()`, `a.min(b)` ([4.9](#49-method-call-syntax)). Their names are not reserved: a function the program declares with the name of a builtin takes its place. A generic function does too: `func max(comptime T: type, a: T, b: T) -> T` is what `max(a, b)` calls in its module (see [8. Generics](#8-generics)), and so does an imported one. The compiler warns where such a function is declared, once for each declaration (each of the functions that share the name, and one a `test` declares, too): `'max' replaces the builtin max in this module`. A parameter that holds a value, or a local variable, with a builtin's name is no function and replaces nothing: `max(a, b)` beside `let max = 3` is still the builtin, and nothing is said. A comptime function parameter ([8.6](#86-comptime-function-parameters)) is a function: in the body of its generic a call of its name calls the function given for it, so `comptime max: (u32, u32) -> u32` is warned of where it is declared, once: `'max' replaces the builtin max in the body of 'app'`.

<!-- spec:begin compile -->

```ents
func max(a: f64, b: f64) -> f64 => if a > b { a } else { b }

func larger(a: u32, b: u32) -> u32 => if a > b { a } else { b }
func best(comptime min: (u32, u32) -> u32, a: u32, b: u32) -> u32 => min(a, b)

export func lowered(x: f64) -> f64 {
  func floor(of: f64) -> f64 => of - 0.5
  let ceil = floor(x)                     // a variable replaces nothing
  return max(ceil, 0.0)
}

test "a function with a builtin's name is what the name calls" {
  assert lowered(2.0) == 1.5 && lowered(-1.0) == 0.0
  assert best(larger, 3, 4) == 4
}
```

```warnings
'max' replaces the builtin max in this module
'min' replaces the builtin min in the body of 'best'
'floor' replaces the builtin floor in the body of 'lowered'
```

<!-- spec:end -->

| Builtin | Operands | Result | Section |
|---------|----------|--------|---------|
| `sqrt`, `ceil`, `floor`, `trunc`, `nearest` | one float | the same float type | [10.1](#101-numeric-builtins) |
| `copysign` | two floats | the float type | [10.1](#101-numeric-builtins) |
| `abs` | one integer or float | the same type | [10.1](#101-numeric-builtins) |
| `min`, `max` | two integers or two floats | their type | [10.1](#101-numeric-builtins) |
| `clz`, `ctz`, `popcnt` | one integer of up to 64 bits, counted in 32 or 64 | `u8` | [10.2](#102-integer-builtins) |
| `mul_hi` | two `u64` | `u64` | [10.2](#102-integer-builtins) |
| `sizeof(T)` | a type | `u32` | [10.4](#104-sizes) |
| `view(T, p)` | a type of numbers, and a pointer or a slice | the memory of `p` seen as `T`s | [10.5](#105-memory-views) |
| `cstr_len(z)`, `cstr(z)` | a `*[!]T` | `u32`, the number of elements before its zero; the `[]T` of them | [2.5](#25-pointer-types) |

A call with another number of operands is an error that says how many it takes (`abs expects 1 argument, got 2`).

### 10.1 Numeric Builtins

| Function | Input | Returns | Description | WASM |
|----------|-------|---------|-------------|------|
| `sqrt(x)` | `f32`/`f64` | same | Square root; NaN for a negative `x` | `f32.sqrt`/`f64.sqrt` |
| `ceil(x)` | `f32`/`f64` | same | Round up | `f32.ceil`/`f64.ceil` |
| `floor(x)` | `f32`/`f64` | same | Round down | `f32.floor`/`f64.floor` |
| `trunc(x)` | `f32`/`f64` | same | Round toward zero | `f32.trunc`/`f64.trunc` |
| `nearest(x)` | `f32`/`f64` | same | Round to the nearest integer, a half to the even one | `f32.nearest`/`f64.nearest` |
| `copysign(x, y)` | `f32`/`f64` | same | `x` with the sign of `y` | `f32.copysign`/`f64.copysign` |
| `abs(x)` | any integer or float | same | Absolute value | float: `f32.abs`/`f64.abs`; signed integer: a `select` of `x` and `0 - x`; unsigned: `x` itself |
| `min(a, b)` | two numbers | their agreed type | The smaller | float: `f32.min`/`f64.min`; integer: a `select` on `lt_s` or `lt_u`, or less for `min(x, 0)` of a signed `x` and `min(x, 1)` of an unsigned one (below) |
| `max(a, b)` | two numbers | their agreed type | The larger | float: `f32.max`/`f64.max`; integer: a `select` on `gt_s` or `gt_u`, or less for `max(x, 1)` of an unsigned `x` (below) |

The [operand rules](#33-variables) apply to `min`, `max` and `abs`. A call on literals gives a literal type. The float builtins need floats. Give a concrete integer a cast, as in `sqrt(n to f32)`. Float literals meet the other float operand’s type or default to `f64`. Thus `sqrt(2.0)` is an `f64`, `sqrt(2.0:f32)` is an `f32` and `sqrt(2)` is an error.

On integers, `min` and `max` compare signed or unsigned as the operands' type says, and `abs` of an unsigned value is the value itself. `abs` of the most negative value of a type wraps back to it, as negating it does: with `x: i8` of -128, `abs(x)` is -128. Of a constant it is an error, `128 does not fit i8` ([4.1](#constants-do-not-wrap)). `min`, `max` and `abs` also take the wide integers, `u128` to `u512`, through functions the compiler adds ([11.5](#115-functions-the-compiler-adds)). `min` and `max` return one of their operands. So `min` of an unsigned type is at most each operand, and has the smallest of their ranges ([Ranged Integers](#ranged-integers)), a constant `K`'s being `#(K + 1)`: with `n: u32`, `min(n, 4)` is a `u32#5`, and with `i: u32#4`, `min(i, 2)` is a `u32#3`, each indexing a table of that many elements with no check. `max` has the larger of its operands' bounds, as values that join do: with `i: u32#4`, `max(i, 2)` is a `u32#4`, `max(i, 7)` a `u32#8`, and `max(i, n)` a plain `u32`. On floats they are the wasm instructions: NaN if either operand is NaN, and `-0.0` below `0.0`.

Three of them need no comparison: for an unsigned `x`, `max(x, 1)` is `(select x (i32.const 1) x)` and `min(x, 1)` is `(i32.eqz (i32.eqz x))`, and for a signed one, `min(x, 0)` is `(i32.and x (i32.shr_s x (i32.const 31)))`. `max(x, 0)` is the `select`, which a release build drops where it can tell that `x` is not negative.

<!-- spec:begin compile -->

```ents
data table = [10:u8, 20, 30, 40]

func clamped(i: u32#4) -> u8 => table[min(i, 2)]   // a u32#3: no check
func capped(n: u32) -> u8 => table[min(n, 3)]       // a u32#4: no check
func raised(i: u32#4) -> u8 => table[max(i, 1)]     // a u32#4: no check
func side(area: f64) -> f64 => area.sqrt()

test "numeric builtins" {
  let x: f64 = -3.7
  assert floor(x) == -4.0
  assert ceil(x) == -3.0
  assert trunc(x) == -3.0
  assert nearest(2.5) == 2.0                 // a half goes to the even neighbour
  assert nearest(3.5) == 4.0
  assert copysign(5.0, -1.0) == -5.0
  assert x.abs() == 3.7
  assert side(9.0) == 3.0
  assert clamped(3) == 30
  assert capped(9) == 40 && capped(1) == 20
  assert raised(0) == 20 && raised(3) == 40
}

test "operands are typed together" {
  let f: f32 = 0.25
  let m: f32 = max(1.0, f)                   // f32, the same as max(f, 1.0)
  assert m == 1.0
  let n: i32 = -7
  let big: i64 = 5000000000
  assert max(n, big) == big                  // i64: n widens
  assert abs(n - 10) == 17
  assert n.min(5) == -7
  let low: i8 = -128
  assert abs(low) == -128                    // wraps, as -low does
  let a: u8 = 200
  let b: i8 = -1
  let lo: i16 = min(a as i16, b)
  assert lo == -1 && max(a as i16, b) == 200
  let r = sqrt(a to f64)
  assert r > 14.14 && r < 14.15
  assert sqrt(16.0) == 4.0
  let small: i8 = abs(-2) + max(3, 7)        // constants: 9, an i8
  assert small == 9 && min(a as u16, 300) == 200 && min(lo, -100) == -100
  assert copysign(a to f32, -1.0:f32) == -200.0:f32
}
```

```ents
func root(n: u8) -> f32 => sqrt(n)
func wide(n: i64) -> f64 => sqrt(n)
func most(a: i32, b: u64) -> bool => max(a, b) > 0
func low(x: u8) -> u8 => min(x, 300)
```

```errors
sqrt requires a float type, got u8: write a cast
sqrt requires a float type, got i64
max: mismatched operands: i32 and u64 (write a cast, as in x as T)
min: cannot assign int(300) to u8
```

<!-- spec:end -->

### 10.2 Integer Builtins

| Function | Input | Returns | Description | WASM |
|----------|-------|---------|-------------|------|
| `clz(x)` | an integer of up to 64 bits | `u8` | Count of leading zero bits (0 to 32 or 64) | `i32.clz`/`i64.clz` |
| `ctz(x)` | an integer of up to 64 bits | `u8` | Count of trailing zero bits (0 to 32 or 64) | `i32.ctz`/`i64.ctz` |
| `popcnt(x)` | an integer of up to 64 bits | `u8` | Count of one bits | `i32.popcnt`/`i64.popcnt` |
| `mul_hi(a, b)` | `u64`, `u64` | `u64` | High 64 bits of the 128-bit product | a call of `$__mul_hi` ([11.5](#115-functions-the-compiler-adds)) |

**The bit counts count the bits of the wasm register the value lives in.** A 32- or 64-bit integer, signed or not, is counted as it is; a `u8`, `u16`, `i8` or `i16` is counted in 32 bits, after the extension arithmetic gives it (zero for an unsigned one, the sign for a signed one, [9.3](#93-wasm-type-mapping)). So `clz(1:u8)` is 31, not 7, `ctz(0:u8)` is 32, and `popcnt(-1:i8)` is 32: wasm has no narrower count, nor a signed one. To count within a `u8`'s own bits, take the 24 extra leading zeros off, `clz(b) - 24`; `ctz` within a `u8` is the 32-bit count of a nonzero `b`, and `min(ctz(b), 8)` for one that may be 0. A wide integer is an error (`popcnt requires an integer of at most 64 bits, got u128`). The result is a `u8`, since it never passes 64, and widens implicitly to any integer type. Arithmetic on the count alone is `u8` arithmetic, which wraps at 256: widen the count first where the result can pass 255 (`ctz(x):u32 * 8`).

`mul_hi` multiplies as unsigned: its operands widen to `u64`, so a `u32` or a `u8` is fine, a literal is a `u64` (`mul_hi(0xFFFFFFFFFFFFFFFF, 2)`), and a signed one is an error (`mul_hi: cannot assign i64 to u64`). The bit counts take a literal in its default type, as [10.1](#101-numeric-builtins)'s builtins do: `clz(1)` counts the zeros of an `i32`, 31.

<!-- spec:begin compile -->

```ents
func bits(x: u64) -> u32 => ctz(x):u32 * 8

test "integer builtins" {
  let n: u32 = 0b00001000
  assert clz(n) == 28
  assert ctz(n) == 3
  assert popcnt(n) == 1
  assert clz(0:u32) == 32
  let count: u32 = popcnt(n)                 // u8 widens to u32
  let big: u64 = 0x500000000
  assert big >> ctz(big) == 5                // the count widens to the u64 it shifts
  assert bits(0) == 512                      // ctz(0) * 8 as a u8 would be 0
  assert n.popcnt() == count
}

func lz8(b: u8) -> u8 => clz(b) - 24           // the leading zeros within a byte

test "a narrower integer is counted in 32 bits" {
  assert clz(1:u8) == 31                     // zero-extended: 24 more leading zeros
  assert ctz(0:u8) == 32
  assert popcnt(-1:i8) == 32                 // sign-extended: 32 one bits
  assert popcnt(255:u8) == 8
  assert lz8(1) == 7
  assert lz8(0) == 8
}

test "mul_hi" {
  assert mul_hi(0xFFFFFFFFFFFFFFFF, 2) == 1
  assert mul_hi(0xFFFFFFFFFFFFFFFF, 0xFFFFFFFFFFFFFFFF) == 0xFFFFFFFFFFFFFFFE
  let a: u32 = 0x80000000
  assert mul_hi(a, 0x400000000) == 2         // a widens to u64
}
```

```ents
func a(x: u128) -> u8 => clz(x)
func b(x: i64, y: i64) -> u64 => mul_hi(x, y)
func c(x: i64) -> f64 => sqrt(x)
```

```errors
clz requires an integer of at most 64 bits, got u128
mul_hi: cannot assign i64 to u64
sqrt requires a float type, got i64
```

<!-- spec:end -->

### 10.3 Memory Builtins

There is no memory builtin. A copy and a fill are assignments to a range ([Filling and Copying](#filling-and-copying)):

| Form | What it does | WASM |
|---|---|---|
| `d[a..b] = s[c..e]`, `d[..] = s` | copies the elements of `s` into the range, which has as many; the two may overlap | `memory.copy` |
| `d[a..b] = v`, `d[..] = 0` | gives each element of the range the value | `memory.fill`, or a loop |

Both count elements, not bytes, and take bounds known only at run time: a range that does not fit, or a copy whose two lengths differ, traps before anything is written. A copy into a slice, `d[..] = s`, copies a run-time number of elements. To copy bytes between places of other element types, range the bytes, `(p as [*]mut u8)[0..n] = (q as [*]u8)[0..n]`: a many-pointer's range has no length to check, so that copy checks nothing.

`memcpy`, `memset` and `memzero` are not builtins: a call of any of them is `unknown identifier 'memcpy'`. `memcpy` was one, and was removed: `memcpy(d, s, n)` is written `d[0..n] = s[0..n]`, which counts elements where `memcpy` counted bytes.

<!-- spec:begin compile -->

```ents
data bytes = mut [0:u8; 8]
data words = mut [1:u32, 2, 3, 4]

func stamp(upper: bool) { bytes[0..4] = if upper { "ABCD" } else { "abcd" } }
func copy_from(s: []u8, n: u32) { bytes[0..n] = s[0..n] }     // a length known at run time, checked
func clear(p: [*]mut u8, n: u32) { p[..n] = 0 }               // through a many-pointer: unchecked

test "copies and fills are range assignments" {
  stamp(true)
  assert bytes[3] == 68
  bytes[..2] = 7                        // two bytes
  assert bytes[1] == 7
  assert bytes[2] == 67
  copy_from("hello", 5)
  assert bytes[4] == 111
  bytes[0..6] = bytes[2..8]             // overlapping: the bytes move down by two
  assert bytes[0] == 108
  words[..2] = 0                        // two elements: the first two words
  assert words[1] == 0
  assert words[2] == 3
  words[..] = 0
  assert words[3] == 0
  clear(words.u8, 3)                    // three bytes: words[0] was 0 already
  assert words[0] == 0
}
```

```ents
data buf = mut [0:u8; 16]

func a() { memcpy(buf, buf, 4) }
func g() { memset(buf, 0, 4) }
```

```errors
unknown identifier 'memcpy'
unknown identifier 'memset'
```

<!-- spec:end -->

**Not implemented:** `memory-size()`, the size of the memory in pages of 64 KiB, and `memory-grow(n)`, which would grow it by `n` pages and give the size it had before, or -1 when it cannot grow (`memory.size` and `memory.grow`). A call of either is a syntax error (`memory` is a keyword, [1.4](#14-reserved-keywords)), and the memory keeps the size it starts with unless the host grows an exported one ([7.3](#73-memory-declarations)).

### 10.4 Sizes

`sizeof(T)` is the number of bytes a value of type `T` takes in memory ([9.6](#96-structs-and-slices-in-memory)): 1 for a `u8` or a `bool`, 4 for any pointer, 8 for any slice, the sum of the fields for a struct (and its padding for an `extern` one, [C Layout](#c-layout-extern)), N times the element for `[N]T`, the tag and its largest payload for an enum ([Memory Representation](#memory-representation)), 0 for `()`. Its operand is a type, never a value: `sizeof(x)` of a variable is a syntax error, so the size of what a variable holds is the size of its type. It is a `u32` constant, which widens as a `u32` does (to a `u64`, not to an `i32` or a `u8`: `cannot assign u32 to u8`), and the compiler knows it wherever a constant is wanted: a length (`[sizeof(Pt) * 4]u8`), a range (`u32#(sizeof(Pt))`), a `def`, a global's initializer, a value in `data`. `sizeof(*[!]T)` is 4, as for any pointer; `[!]T` without its `*` is refused, there as anywhere ([2.5](#25-pointer-types)).

<!-- spec:begin compile -->

```ents
type Pt = (x: i32, y: i32)

def pt_size = sizeof(Pt)
data buf = mut [0:u8; sizeof(Pt) * 4]       // room for four

test "sizes" {
  assert sizeof(u8) == 1
  assert sizeof(bool) == 1
  assert sizeof(u128) == 16
  assert sizeof(*u64) == 4
  assert sizeof([]u8) == 8
  assert sizeof((a: u8, b: u32)) == 5
  assert sizeof([3]u16) == 6
  assert pt_size == 8
  assert buf.len == 32
  let wide: u64 = sizeof(Pt)                // a u32 widens
  assert wide == 8
}
```

```ents
func b() -> u8 => sizeof([300]u8)
```

```errors
cannot assign u32 to u8: 300 does not fit
```

<!-- spec:end -->

### 10.5 Memory Views

`view(T, p)` is the memory `p` reaches seen as elements of `T`, keeping `p`'s extent: the type view `p.T` ([Type Views](#type-views)) for any type with a known byte representation, a struct, a tuple or an array of numbers among them. A slice gives a `[]T` of `p.len × sizeof(U) / sizeof(T)` elements, rounded down; a pointer to `S` bytes a `*[S / sizeof(T)]T`; a `[*]U` a `[*]T`. It is as mutable as `p`, where what `p` reaches is viewable itself; otherwise it only reads, as a type view does. `T` is viewable only where every bit pattern is a value: a `bool`, a ranged integer, an enum, a pointer, a slice or an optional, or a struct holding one, is refused (`cannot view memory as Flag: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern`). So are a terminated array, and an optional pointer or slice, as for a type view.

<!-- spec:begin compile -->

```ents
type Pt = (x: i32, y: i32)

data raw = mut [1:u8, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 9, 9, 9, 9]

func points(s: []u8) -> []Pt => view(Pt, s)

test "view sees bytes as structs" {
  let ps = points(raw)
  assert ps.len == 2                          // 20 bytes: two 8-byte points
  assert ps[1].y == 4
  let first = view(Pt, raw)                   // a *mut [2]Pt
  first[0].x = 7
  assert raw[0] == 7
}
```

```ents
type Flag = (on: bool, n: u8)

func f(s: []u8) -> u32 => view(Flag, s).len
func g(z: *[!]u8) -> u32 => view(u32, z).len
```

```errors
cannot view memory as Flag: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view *[!]u8 as u32
```

<!-- spec:end -->

---

## 11. WebAssembly Reference

A program compiles to one wasm module, and the language promises how: what each type is held as ([9.3](#93-wasm-type-mapping)), how it lies in memory ([9.6](#96-structs-and-slices-in-memory)), and the instructions of this chapter. Nothing runs that the source does not show, but for the few functions of [11.5](#115-functions-the-compiler-adds).

The compiler targets WebAssembly 2.0 engines, and writes only what a program needs of them: multi-value results, mutable globals, bulk memory (`memory.copy`, `memory.fill`) where a range is filled or copied, or a value of six parts or more is copied from one place in memory to another or cleared ([11.4](#114-memory-access)), and sign extension where a narrow signed integer is normalized ([9.3](#93-wasm-type-mapping)). So one that does none of these uses no bulk memory. Only `within` needs a saturating conversion. [11.1](#111-widening-instructions-implicit) and [11.2](#112-explicit-cast-instructions) list the conversion instructions. SIMD is a future addition ([15](#15-future-additions)). Nothing newer is written (reference types, typed function references, GC, tail calls).

### 11.1 Widening Instructions (implicit)

| Conversion | Instruction |
|------------|-------------|
| an integer of up to 32 bits to a wider one of up to 32 bits | none |
| an integer of up to 32 bits to `i64` or `u64` | `i64.extend_i32_s` / `_u` |
| `f32` → `f64` | `f64.promote_f32` |
| an integer → a wide integer (`u128` ...) | the value in the lowest limb; the others 0 for an unsigned value, its sign for a signed one |
| a ranged integer → a narrower type that holds its range | none between two `i32`s; `i32.wrap_i64` from an `i64`; the lowest limb of a wide integer, then the wrap. No mask: the value already fits |

In a wasm `i32`, an integer of up to 32 bits is already zero- or sign-extended ([9.3](#93-wasm-type-mapping)), so widening among them emits nothing. `_s` or `_u` follows the signedness of the type widened: a `u32` becomes the `i64` of the same number.

A narrow value loaded, stored or converted straight to or from a 64-bit register uses the 64-bit instruction.

<!-- spec:begin compile -->

```ents
memory 1
type Pair = (a: u8, b: u8)
func read(p: *Pair) -> u64 => p.b
```

```wat same-wasm
(module
  (memory 1)
  (func $read (param $p i32) (result i64)
    (i64.load8_u offset=1 (local.get $p))))
```

```ents
memory 1
func write(p: *mut u16, v: u64) { p.* = v to u16 }
```

```wat same-wasm
(module
  (memory 1)
  (func $write (param $p i32) (param $v i64)
    (i64.store16 (local.get $p) (local.get $v))))
```

```ents
func low(v: i64) -> i64 => v to i8
```

```wat same-wasm
(module
  (func $low (param $v i64) (result i64)
    (i64.extend8_s (local.get $v))))
```

<!-- spec:end -->

### 11.2 Explicit Cast Instructions

| Conversion | Instruction |
|------------|-------------|
| `i64`, `u64` → `i8`, `i16`, `i32` → `i64` | `i64.extend8_s`, `i64.extend16_s`, `i64.extend32_s` |
| `i64`, `u64` → `u8`, `u16` → `i64` or `u64` | `i64.and` with 255 or 65535 |
| `i64`, `u64` → `u32` → `i64` or `u64` | `i32.wrap_i64` then `i64.extend_i32_u` (two bytes, shorter than a mask) |
| `i64`, `u64` → an integer of up to 32 bits | `i32.wrap_i64`, then as below for a narrower one |
| to `u8`, `u16` | `i32.and` with 255 or 65535, where the value is read ([9.3](#93-wasm-type-mapping)) |
| to `i8`, `i16` | `i32.extend8_s` or `i32.extend16_s`, where the value is read |
| between signed and unsigned of one width, `i32` ↔ `u32` | none: the same bits |
| an integer of up to 32 bits → `f32` | `f32.convert_i32_s` / `_u` |
| an integer of up to 32 bits → `f64` | `f64.convert_i32_s` / `_u` |
| `i64`, `u64` → `f32` | `f32.convert_i64_s` / `_u` |
| `i64`, `u64` → `f64` | `f64.convert_i64_s` / `_u` |
| `f64` → `f32` | `f32.demote_f64` |
| `f32`, `f64` → `i32`, `u32` | `i32.trunc_f32_s` / `_u`, `i32.trunc_f64_s` / `_u` |
| `f32`, `f64` → `i64`, `u64` | `i64.trunc_f32_s` / `_u`, `i64.trunc_f64_s` / `_u` |
| `f32`, `f64` → a narrower integer | the 32-bit truncation, then the mask or `i32.extend8_s` / `i32.extend16_s` where the value is read |
| a wide integer → a narrower integer | its lowest limb, then as above |
| `bool` → an integer | none: it is 0 or 1 |
| a pointer → another pointer, `u32` or `i32` | none |
| `i64`, `u64` → pointer | `i32.wrap_i64` |
| Float ↔ integer of equal width, `asbits` | `i32.reinterpret_f32`, `i64.reinterpret_f64`, `f32.reinterpret_i32`, `f64.reinterpret_i64` |
| Float → 32- or 64-bit integer, `within` | `i32.trunc_sat_f32_s`, `i64.trunc_sat_f64_u` and the other widths and signs |

A float truncates toward zero, and the `trunc` instructions trap on NaN, an infinity or a value the 32- or 64-bit integer cannot hold ([9.7](#97-traps)). **Not implemented:** a cast between a float and a wide integer (`cannot cast u128 to f64: not supported yet`).

### 11.3 Control Flow Instructions

| Encantis | WASM |
|----------|------|
| `if`/`elif`/`else` | `if`/`else`, an `elif` as an `if` in the `else` (an `elif let` as the test of an `if let` there); `(if (result T) ...)` where it gives a value. The code of the kth branch is k `if`s deep, and a chain takes any number of branches up to the limit of [2.12](#212-limits) (`spec/checks.md` runs one of 200). The command line released today, which assembles with wabt, writes a chain of more than 64 branches, or one that nested would be too deep for wabt to read (about 150), flat instead: one `block` holds an `if` for each branch, whose `then` leaves the block with its value (`br`), and then the `else` (`unreachable` for a chain of `if let`s that names every variant), and it writes a function whose code would still be too deep again with each chain in the form that nests less; the tests of an enum's load and store are written the same way |
| `while c { ... }` | `(block $break (loop $continue (br_if $break (i32.eqz c)) ... (br $continue)))` |
| `loop { ... }` | `(block $break (loop $continue ... (br $continue)))` |
| `loop name { ... }` | `(block $name.break (loop $name ... (br $name)))` |
| `do { ... }`, `do name { ... }` | `(block $do ...)`, `(block $name ...)` |
| `for i in n { ... }` | `(local.set $i (i32.const 0)) (if $break G (then (loop $__next (block $continue ...) (br_if $__next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) n)))))`. The guard `G` is `n` for an unsigned count, and `(i32.gt_s n (i32.const 0))` for a signed one. A constant count has no guard: above 0 it is `(local.set $i (i32.const 0))` and the `loop` alone, in a `(block $break ...)` where the body breaks, and 0 or a negative one is nothing at all. `n` is read where it is written when it is a number (a literal, a `def` of one, the `.len` of a fixed array, `*[N]T` or `[N]T`), or a variable or a field of one, held in a local or a global, that the body does not change (a global only when the body calls nothing); anything else is evaluated once, into a local of its own, before `$i` is set |
| `for x in s { ... }`, `s` a slice | `s` (its address and length) `(local.set $left) (local.set $p) (if $break (local.get $left) (then (loop $__next X (block $continue ...) (local.set $p (i32.add (local.get $p) (i32.const W))) (br_if $__next (local.tee $left (i32.sub (local.get $left) (i32.const 1)))))))`, where `W` is the element's size and `X` loads the element at `$p` into `x` ([11.4](#114-memory-access)) |
| `for x in p { ... }`, `p` a `*[N]T` | `(local.set $p p) (local.set $end (i32.add (local.get $p) (i32.const N*W))) (block $break (loop $__next X (block $continue ...) (br_if $__next (i32.ne (local.tee $p (i32.add (local.get $p) (i32.const W))) (local.get $end)))))`; for `N` = 0, `(drop p)` and no loop |
| `for i, x in ...` | `(local.set $i (i32.const 0))`, which comes before the slice or pointer is evaluated, and then the count loop `for i in n` over the length `n` (`N`, or the slice's length), whose pass sets `x` from the element at `(i32.add P (i32.mul (local.get $i) (i32.const W)))`, `P` the address: the slice's or pointer's parts are read where they are when each is a constant or a variable the body doesn't change, and else set to `$p` and `$left` first. A `*[0]T` is `(drop p)` after `$i` is set, and a `*[!]T` and an array whose elements have no bytes are walked as without `i`, with `(local.set $i (i32.add (local.get $i) (i32.const 1)))` after each pass |
| `for x in s[a..b] { ... }`, `a` not 0 | `(if $break (i32.ne a b) (then (local.set $p a) (loop $__next X (block $continue ...) (br_if $__next (i32.ne (local.tee $p (i32.add (local.get $p) (i32.const 1))) b)))))`, where `X` loads the element at `(i32.add S (i32.mul (local.get $p) (i32.const W)))`, `S` the address of `s`; with an index, `(local.set $i (i32.sub (local.get $p) a))` comes first in each pass. Over `s[a..b] ?? []` the guard is `(i32.and (i32.lt_u a b) (i32.le_u b len))`, and where `b` is the length `(i32.lt_u a len)`. A bound the body changes is held in a local of its own. A range `w[a..a + n]` is walked as any slice, by its count `n` |
| `break`, `break when c` | `br` and `br_if` to the end of the innermost loop or `do`: `$break`, `$do` |
| `break name`, `break name when c` | `br $name`, `br_if $name c` for a `do`; `$name.break` for a `loop` |
| `continue`, `continue when c` | `br` and `br_if` to the loop's head, or in a `for` to its step |
| `continue name`, `continue name when c` | `br $name`, `br_if $name c` |
| `return`, `return x when c` | `return`, `(if c (then x (return)))` |
| `a && b`, `a \|\| b` | `(if (result i32) a (then b) (else (i32.const 0)))`, `(if (result i32) a (then (i32.const 1)) (else b))` |
| `if let`, `??` | an `if` on the check: the index against the length, the range against its bounds, the pointer against 0 |
| `defer e` | `e` written out at each exit from its block, after any return value is computed ([Defer](#defer)) |
| `assert c` | `(if (i32.eqz c) (then (unreachable)))` |

An `if` chain is never a `br_table`: its conditions are tested one after another. A `return` that ends a function's body, and the end of a body with named results, leave the value where the body ends, which is the function's result: no `return` instruction. A body that can't reach its end (a `loop` that only `return` leaves, `if` branches that each return) ends in an `unreachable` that never runs, for the validator: every path through a function with results returns a value, as the checker requires.

Every count loop has the one form above, whatever its count, but for the guard a constant count does without. It tests the count once, before its first pass, and then the stepped `$i` at the bottom, in the `br_if` that branches back, which reads `$i` from the step's `local.tee`. In a release build this is smaller than a loop tested at its top for a constant count and for a computed one, and it can be a few bytes larger for a variable count (a signed one most) and for some bodies, such as one that starts with a `break when`. Past its guard a signed count is above 0, so the bottom test is unsigned for it too, and `$i` is compared as the `u32` it is, whatever the body assigns it ([Loop Variables](#loop-variables)). An element walk never compares the pointer with an address past the elements by size: a `*[N]T` with `N` above 0 has a first pass, so its walk is tested after each pass, for the pointer being at the end address, `i32.ne` and not `i32.lt_u`, and a slice walk tests its length once and then counts the elements it has left, at the bottom of each pass. A walk with an index is the count loop over it, which needs no pointer: the element's address is computed from the index, which the body can't assign ([Loop Variables](#loop-variables)). Each runs one pass per element from any address, also when the address after the last element wraps past 2^32, and `len * W` is never computed ([Elements](#elements)). The labels are those of the other loops: `break` branches to `$break`, which is the `if` of a count loop (the `block` around the `loop` of a constant count), and `continue` to the end of the `$continue` block, which is followed by the step.

### 11.4 Memory Access

A value in memory is read and written one wasm value at a time, at its offset ([9.6](#96-structs-and-slices-in-memory)), but for a copy from memory to memory, below:

| Type | Load | Store |
|------|------|-------|
| `i8` | `i32.load8_s` | `i32.store8` |
| `u8`, `bool` | `i32.load8_u` | `i32.store8` |
| `i16` | `i32.load16_s` | `i32.store16` |
| `u16` | `i32.load16_u` | `i32.store16` |
| `i32`, `u32`, a pointer | `i32.load` | `i32.store` |
| `i8`, `u8` to or from a 64-bit register | `i64.load8_s`, `i64.load8_u` | `i64.store8` |
| `i16`, `u16` to or from a 64-bit register | `i64.load16_s`, `i64.load16_u` | `i64.store16` |
| `i32`, `u32` to or from a 64-bit register | `i64.load32_s`, `i64.load32_u` | `i64.store32` |
| `i64`, `u64` | `i64.load` | `i64.store` |
| `f32`, `f64` | `f32.load`, `f64.load` | `f32.store`, `f64.store` |
| a wide integer | one `i64.load` per limb, from the lowest | one `i64.store` per limb |
| a slice, a struct, a fixed array | one access per part, each at its offset | the same |

A constant offset is the instruction's `offset=` immediate: `p.y` of a `*Point` with `type Point = (x: f32, y: f32)` is `(f32.load offset=4 p)`. So is the offset of a field of a field, and of a field of an indexed element: `xs[i].y` of a `*[4]Point` is `(f32.load offset=4 (i32.add xs (i32.mul i (i32.const 8))))`. A field read or written by itself and a whole struct read or written are alike: the address and the offset are added without wrapping, so an access that would pass the end of a 32-bit address traps. (A `memory.copy` or `memory.fill` has no `offset=`: it is given the address `&` of the place gives, which wraps.) An index computes the address as the start plus the index times the element's size. It wraps at 32 bits, so that of a constant index is an add and not an `offset=`: `p[3]` of a `[*]u32` is `(i32.load (i32.add p (i32.const 12)))`, and `p[0]` is `(i32.load p)`. A constant address that the loads or stores of one value share is written out at each, or held in a local where that is shorter. The alignment the instructions declare is the natural one, which is only a hint: a field of a packed struct may lie at any address ([9.0](#90-data-layout)), and an unaligned access gives the same result.

**Copies from memory to memory.** A value of several parts that is stored in one place in memory and read from another is moved as its bytes, whatever the two places are: `p.* = q.*`, `p.items = q.items`, `xs[i] = ys[j]`, and an array given to a range, `p[..] = q.items`. So is the one of two places that a `??` gives, `p.row = p.rows[n] ?? q.row`, and a part of it, `(p.rows[n] ?? q.row)[1]`, is loaded alone. A part is a wasm value, as in the table: a `[3]f32` has three, a slice two. Up to five parts are moved in loads and stores as wide as the size allows, eight bytes at a time and then four, two and one, so 12 bytes are an `i64` and an `i32`. Six parts or more are one `memory.copy`, or one load and store where they are 8 bytes. (A `memory.copy` is smaller than any two loads and stores; under six parts it is slower.)

All of the value is read before any of it is written, so the places may overlap. The target's address is evaluated first, then the source's. A `memory.copy`, or one store, that doesn't fit in memory traps before it writes anything; of several stores, those before the one that traps have written.

Where the two places have the same layout, the same parts at the same offsets, the bytes move, whatever they are: `p.* = q.*`, `p[..] = q.*` and `p[..] = q[..]` do the same. So the padding of an `extern` struct, and that of an enum, whose parts are its tag and the fields of each variant, is moved along with the value. **Padding holds nothing:** it is no part of a value, whatever writes the value may write it, and nothing should be kept there. A value that meets a struct type with its fields in another order, and one converted on its way (`p[..] = q.* : [2]u32#256` with `q` a `*[2]u8`), are loaded and stored part by part. So is a value held in registers: a parameter, a `let`, a call's result.

**Literals of one byte.** A literal of several parts that are constants and whose bytes are all the same (`p.v = (0.0, 0.0, 0.0)`, `p.* = [0; 100]`, `p.* = [7:u8; 20]`) is written by the same rule: up to five parts in stores as wide as the size allows, six or more as one `memory.fill`, or one store where they are 8 bytes of zeros or ones. Padding in it is written with it. Any other literal is a store for each part, which leaves the padding as it was.

<!-- spec:begin compile -->

```ents
type V3 = (x: f32, y: f32, z: f32)
type Body = (id: u32, at: V3, cells: [1000]u8)

func move(p: *mut Body, q: *Body) { p.at = q.at }
func copy(p: *mut Body, q: *Body) { p.cells = q.cells }
func stop(p: *mut Body) { p.at = (0.0, 0.0, 0.0) }
func clear(p: *mut Body) { p.* = (0, (0.0, 0.0, 0.0), [0; 1000]) }
```

```wat
(func $move (param $p i32) (param $q i32)
  (local.get $p) (i64.load offset=4 (local.get $q))
  (local.get $p) (i32.load offset=12 (local.get $q))
  (i32.store offset=12)
  (i64.store offset=4)
)
(func $copy (param $p i32) (param $q i32)
  (memory.copy (i32.add (local.get $p) (i32.const 16)) (i32.add (local.get $q) (i32.const 16)) (i32.const 1000))
)
(func $stop (param $p i32)
  (i64.store offset=4 (local.get $p) (i64.const 0))
  (i32.store offset=12 (local.get $p) (i32.const 0))
)
(func $clear (param $p i32)
  (memory.fill (local.get $p) (i32.const 0) (i32.const 1016))
)
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
type Row = (id: u8, cells: [6]u8)
type Port = extern (a: u8, b: u32)

data rows: *mut [3]Row = mut [(1, [1; 6]), (2, [2; 6]), (3, [3; 6])]
data ports: *mut [2]Port = mut [(1, 2), (3, 4)]

test "a copy gives the target what the source held" {
  rows[1] = rows[0]                             // 7 bytes in 7 parts: one memory.copy
  assert rows[1].id == 1 && rows[1].cells[5] == 1 && rows[2].id == 3
  let bytes = rows as [*]mut u8
  bytes[0..6] = [1, 2, 3, 4, 5, 6]
  let next = (&bytes[1]) as *mut [6]u8
  next.* = (bytes as *[6]u8).*                  // the two places overlap
  assert next[0] == 1 && next[5] == 6
}

test "a copy moves the padding too" {
  let bytes = ports.u8                          // a *mut [16]u8
  bytes[1] = 7                                  // between a and b of the first
  ports[1] = ports[0]                           // one i64
  assert ports[1].a == 1 && ports[1].b == 2
  assert bytes[9] == 7
}
```

<!-- spec:end -->

### 11.5 Functions the Compiler Adds

A few operations are calls of a function that the compiler adds to the module, once, where the program uses them:

- `$__mul_hi`, for `mul_hi` ([10.2](#102-integer-builtins));
- `$__w…`, one for each operation on a wide integer (`u128` to `u512`) that the program uses: arithmetic, shifts and rotations, the comparisons `<`, `<=`, `>` and `>=`, negation, `min`, `max`, `abs`, sign extension, and the store of one into an array literal. `&`, `|`, `^`, `~`, `==` and `!=` are written in place, one `i64` instruction for each limb (`==` joins the limbs' `i64.eq`s with `i32.and`), where each operand is a variable, a field or a constant; with an operand that is a call or another computed value they are a `$__w…` call too;

`encantis test` compiles each `test` block as a function of its own, and imports `__assert_fail` from the module `test`: there a false `assert` calls it with the source position before it traps, so the runner can say where. The position is the offset of the `assert` in its file, passed as a constant: nothing is laid out for it. There too, each read of a plain pointer in a global that has no value ([3.3](#globals-with-no-value)) is tested for 0 first, and calls it with a negative number, which says which read it is. So is a cast to a ranged type or of a number to a plain pointer, whose value goes through a function (`$__cast_below_i32`, `$__cast_not_0`) that tests it and gives it back. A program built otherwise has none of this.

---

## 12. Tests

A `test` block is code that a module runs to check itself. It stands in the module beside the code it tests, and it is compiled only when tests are run: `encantis test` builds the module with its tests, while `encantis compile`, `wasm` and `run` leave the tests out, with everything declared inside them. `encantis check` checks them as part of the module.

### 12.1 Writing a Test

`test` is followed by the test's name, a string that is not empty, and a block. The block holds statements, as a function body does, and `assert` states what must hold:

<!-- spec:begin compile -->

```ents
export func area(w: u32, h: u32) -> u32 => w * h

test "the area of a square" {
  let side: u32 = 3
  assert area(side, side) == 9
  assert area(side, 0) == 0
}
```

<!-- spec:end -->

A test is declared at module level or inside another test. Its statements are the body of a function with no parameters and no result: a `let` in it is a variable of that test, a `defer` in it runs when the test ends, and a bare `return` ends the test, which then passes: write it last in its block, or with `when` (`return when done`). `return` takes the expression on the next line ([5.3](#53-control-statements)), so a `return` on its own line followed by `assert c` is `unknown identifier 'assert'`. A `return` with a value is an error, as in any function with no result: a `return` followed by a line `bump()` is `return bump()`, and with a `bump` that returns a `u32` it is `cannot assign u32 to ()`. A test calls any function of the module, exported or not, and reads and writes the module's globals and memory.

<!-- spec:begin compile -->

```ents
global calls: u32 = 0

func bump() -> u32 {
  calls += 1
  return calls
}

test "a return ends the test" {
  return
  bump()
}

test "no value" {
  return 5
}
```

```errors
cannot assign u32 to ()
cannot assign int(5) to ()
```

<!-- spec:end -->

`test` and `assert` are not reserved words: they can name a variable or a function.

### 12.2 `assert`

`assert condition` is a statement that traps when its condition, a `bool`, is false; [Assertions](#assertions) gives its rules and the code it compiles to. It is not only for tests. In a function it is a run-time check that stays in the compiled program, and a false condition stops the program with a trap, as the library's allocator does when it runs out of room ([The Library](#13-the-library)):

<!-- spec:begin compile -->

```ents
// Half of an even number; an odd one is a mistake of the caller's
export func half(n: u32) -> u32 {
  assert n % 2 == 0
  return n / 2
}

test "half of an even number" {
  assert half(10) == 5
}
```

<!-- spec:end -->

`half(3)` traps. A trap ends the whole call: deferred calls ([Defer](#defer)) do not run. A false `assert` written in a test's own statements also tells `encantis test` its line, before it traps ([Running Tests](#125-running-tests)).

### 12.3 Groups

A test that holds other tests is a group. Its nested tests are run, each reported by its name after the group's: `rectangles > one row`. What a group declares is seen by the tests nested after the declaration (its functions too, [12.4](#124-declarations-in-a-test)), so a group declares what its tests share before them. The tests of a file run in the order they are written, on one instance of the module, so what one test leaves in a global or in memory is there for the next:

<!-- spec:begin compile -->

```ents
global calls: u32 = 0

export func area(w: u32, h: u32) -> u32 {
  calls += 1
  return w * h
}

test "a square" {
  assert area(3, 3) == 9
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
  assert calls == 3
}
```

<!-- spec:end -->

A group holds declarations and tests, and runs only its tests. A statement written in a group, beside its tests, is an error, said at the group's first one (`a test that holds tests runs only them: move this statement into a test of its own`). Put statements only in a test that holds no tests:

<!-- spec:begin compile -->

```ents
test "group" {
  assert true
  test "inner" {
    assert true
  }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
```

<!-- spec:end -->

Since a group's statements are refused, its variables never get a value: the tests nested in a group cannot use them, and a function declared at its top cannot either. The tests nested in it see the group's `def`s, `data`, functions and imports, not its variables:

<!-- spec:begin compile -->

```ents
test "rectangles" {
  let base: u32 = 1
  func plus(x: u32) -> u32 => x + base
  test "inner" {
    assert plus(1) == 2
    assert base == 1
  }
}
```

```errors
a test that holds tests runs only them
'base' is a variable of the group "rectangles", whose statements are never run (12.3): a function declared at its top cannot use it
'base' is a variable of the group "rectangles", whose statements are never run (12.3): a test nested in it cannot use it
```

<!-- spec:end -->

(`plus` is then taken to capture nothing, so its call in `inner` says nothing more.)

### 12.4 Declarations in a Test

A test is a scope of its own. It can declare `def`, `data`, functions and imports, and these are the test's own: they are seen inside the test, and in the tests nested in it, and nowhere else. Module code, a generic's instances and the other tests never see them, and what a test declares changes what no name means outside it: a later test that uses a name only an earlier test declares is told `unknown identifier 'f'`, as in a build without tests.

- A `def` or a `data` block declared in a test is seen from its declaration to the end of the test. It may take a name of the module, which then means the test's inside that test only, below its declaration. The rest of the module, and the test above the declaration, read the name as the module's.
- A function declared in a test is a nested function of the test ([Nested Functions](#nested-functions)), the test's body being the body it is nested in. Each function declared directly in a test is seen from its declaration to the end of the test, with the tests nested in it after it, so it calls itself and those declared before it; code above it does not see it (`'f' is used before its declaration: ...`). It declares no function of its own (`a nested function cannot declare a function: ..., in the test around it`). One declared in a block of the test (a branch, a loop body) is seen in that block. Each reads and assigns the test's variables declared before it, and its own parameters, results and variables take no name of a variable it could use. One at the top of a group cannot use the group's variables ([12.3](#123-groups)). A function declared in a test needs a name (`a function declared in a test needs a name: func name(x: T) -> R => ...`).
- A function declared in a test is not given for a comptime function parameter, as no nested function is (`argument 1 of 'apply' must be a function declared at module level: 'tf' is declared in a test`, [8.6](#86-comptime-function-parameters)). A function the test imports from the host can be: the instance calls the import. Such an instance exists in the test build of the test's own file only: building the tests of a module that imports this one leaves it out, with the tests it serves ([12.5](#125-running-tests)). A function the test imports from another source module is that module's function, as one the module imports is: its instance is the one that module code giving the function gets ([8.4](#84-instances)). Outside the test a name only the test declares is none (`argument 1 of 'apply' must be the name of a function: k is a comptime function parameter`).
- An import declared in a test is part of the test build only: a host function, a host global or a source file ([7.1](#71-imports)) that only tests use is no part of the compiled program, nor of a program that imports the module, nor of the test build of a module that imports this one. A host global imported there gets the stand-in of [12.6](#126-the-test-host). It is seen from its declaration to the end of the test.

<!-- spec:begin compile -->

```ents
def wide = 3

test "a test's def is seen from its declaration on" {
  let before: u32 = wide         // the module's wide: 3
  def wide = 10
  assert before == 3
  assert wide == 10
}
```

```ents
test "a function declared in a test uses the test's variables" {
  let seen: u32 = 0
  func see(x: u32) { seen += x }
  see(2)
  see(3)
  assert seen == 5
}
```

```ents
test "a function of a test calls itself and those before it" {
  func is_even(n: u32) -> bool => if n == 0 { true } elif n == 1 { false } else { is_even(n - 2) }
  func is_odd(n: u32) -> bool => !is_even(n)
  assert is_even(10)
  assert !is_odd(4)
}

test "another test declares its own of the names" {
  func is_even(n: u32) -> bool => n % 2 == 0
  assert is_even(6)
}
```

```ents
func apply(comptime k: () -> u32) -> u32 => k()

test "a function a test imports is given, one it declares is not" {
  import "env" "now" func now() -> u32
  func two() -> u32 => 2
  assert apply(now) >= 0
  assert apply(two) == 2
}
```

```errors
argument 1 of 'apply' must be a function declared at module level: 'two' is declared in a test
```

What one test declares, the next does not see, and module code never does:

```ents
test "a" {
  func helper() -> u32 => 1
  data table = [1:u8, 2]
  assert helper() == 1 && table[0] == 1
}

test "b" {
  assert helper() == 1
  assert table[0] == 1
}

export func use() -> u32 => helper()
```

```errors
unknown identifier 'helper'
unknown identifier 'table'
unknown identifier 'helper'
```

```ents
test "a function's parameter takes no name of the test's variables" {
  let x: u32 = 4
  func double(x: u32) -> u32 => x * 2
  assert double(x) == 8
}
```

```errors
'x' is already declared: a parameter of a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
```

<!-- spec:end -->

A test cannot declare a `global`, a `type`, a `memory` or an `export` (a syntax error), a generic function or a generic type ([8. Generics](#8-generics)). A function or an import declared in a test takes a name that nothing seen there has: no name of the module (a function, a global, a `def`, a `data` block, an import) and none of what the test and the groups around it declare. So a test cannot stand in for a module function, and the module's code means in the test build what it means in the build that ships. The error ends with where the first declaration of the name is, as [3.3](#33-variables) says. The one exception is a function or a global of another source module imported again under the name the module imports it by, which is that one again ([3.4](#34-functions)), also where the two imports spell the file's path differently (`./lib`, `./lib.ents`). The same host function imported again under the name is refused, whatever its parameters, as at module level a second import of one name is ([7.1](#71-imports)). Nor do two functions or imports of one test share a name, whatever their parameters. The second is refused, and the first is the name all the same, so that the calls written for it say nothing more. A test nested in another cannot declare again what the other declares; two tests side by side can each declare a function of one name.

<!-- spec:begin compile -->

```ents
def size = 4
func hash(k: u32) -> u32 => k
import "env" "log" func log(x: u32)

test "what a test cannot declare" {
  func size() -> u32 => 4
  func log(x: u32) { }
  import "env" "warn" func log(x: u32)
  import "env" "log" func log(x: u32)
  func hash(k: u32) -> u32 => 0
  func pick(comptime T: type, a: T) -> T => a
  func Box(comptime T: type) -> type => (v: T)
  func twice(x: u32) -> u32 => x * 2
  func twice(x: u64) -> u64 => x * 2
  import "env" "twice" func twice(x: f64) -> f64
  test "nested" {
    func twice(x: u32) -> u32 => x
    assert true
  }
}
```

```errors
'size' is already declared: a function declared in a test cannot reuse the name of a def (first declared at 1:5)
'log' is already declared: a function declared in a test cannot reuse the name of an import (first declared at 3:25)
'log' is already declared: an import in a test cannot reuse the name of an import (first declared at 3:25)
'log' is already declared: an import in a test cannot reuse the name of an import (first declared at 3:25)
'hash' is already declared: a function declared in a test cannot reuse the name of a function of the module (first declared at 2:6)
a generic function is declared at module level, not inside a test
a generic type is declared at module level, not inside a test
'twice' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 13:8)
'twice' is already declared: an import in a test cannot reuse the name of a nested function in scope (first declared at 13:8)
'twice' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 13:8)
```

A name that only a test declares or imports is no function outside that test, even below it:

```ents
func apply(comptime k: () -> u32) -> u32 => k()

test "declares tf" {
  func tf() -> u32 => 2
  assert tf() == 2
}

export func below() -> u32 => apply(tf)

test "a later test" {
  assert apply(tf) == 2
}
```

```errors
argument 1 of 'apply' must be the name of a function: k is a comptime function parameter
argument 1 of 'apply' must be the name of a function: k is a comptime function parameter
```

<!-- spec:end -->

### 12.5 Running Tests

`encantis test file.ents` checks the module with its tests, compiles it, starts one instance of it and runs its tests in the order they are written. Given a directory, it does this for every `.ents` file under it, each the entry of a program of its own: a module that two of them import starts afresh for each, and the files run in no set order. Only the tests of the files named are the program's: those of a module that it imports are neither loaded nor checked. A file that only such a test imports ([12.4](#124-declarations-in-a-test)) is not read and need not be there, and an error in such a test is said where that module is the entry, by `encantis check` or `encantis test` of its own file, and nowhere else.

A test passes when its statements run to their end (or to a `return`). It fails when an `assert` in it is false or when anything it calls traps: a false `assert` in a function, an import the test host does not provide (below), a division by zero, an access past the end of memory, a read of a global that is not set or a cast that is not true (both below). Each test is reported on a line of its own, a failing `assert` of the test's own statements with its file, line and source, such a read with these and the global's name, such a cast with these and its type, any other trap with what the engine says of it (`RuntimeError: Division by zero`), and a summary follows. Were the last `assert` of `no rows` above `assert strip(0) == 1`, in a file `area.ents`, `encantis test area.ents` would print:

```text
  pass: a square
  pass: rectangles > one row
  FAIL: rectangles > no rows
         area.ents:20: assert strip(0) == 1
  pass: the tests share one instance of the module

3 passed, 1 failed
```

The exit status is 1 when a test fails and 0 otherwise. A file that does not check prints its errors and counts as one failure. A module that does not start (its start function traps, or its data does not fit its memory) fails each of its tests with `the module did not start: ...`. `--json` adds a last line with the counts and, for each test, its file, its name, whether it passed and the error it failed with. A file with no tests is still checked: if it has errors they are printed and it counts as one failure, as any file that does not check; if not, it is skipped. When no file has any tests the command says `No tests found`.

**Globals that are not set.** A read of a plain pointer in a global that has no value ([3.3](#globals-with-no-value)) traps while it is not set, and the report names the global, or the part of it that was read, and the place of the read:

```text
  FAIL: a draw before any generator
         rng.ents:8: 'gen' is read before it is set: gen.state = gen.state * 1103515245 + 12345
  pass: a generator that is made
```

A global that one test sets stays set for the next ones of the file, as everything else a test leaves does ([12.3](#123-groups)). So a test that needs `init()` and doesn't call it fails only where no test before it has called it. To see that a test does its own `init()`, run it alone, with `encantis test rng.ents --only "<name>"` (below). What the program sets once, at its first use, is set once for all the tests:

<!-- spec:begin compile -->

```ents
type Rng = (a: u32)

global ready = false
global gen: *mut Rng

data cell: *mut Rng = mut (a: 7)

func next() -> u32 {
  if !ready {
    gen = cell
    ready = true
  }
  gen.a += 1
  return gen.a
}

test "first" {
  assert next() == 8
}

test "second" {
  assert next() == 9      // ready is true, and gen is still set
}
```

<!-- spec:end -->

**Casts that are not true.** Two casts say something of their value that no other build checks: one to a ranged type, that it is in the range ([2.1](#ranged-integers)), and one of a number to a plain pointer, that it is not 0 ([2.5](#25-pointer-types)). Here each traps where that is wrong, whatever is done with the value, and the report names the cast's type and place:

```text
  FAIL: past the table
         pick.ents:3: the cast to u32#4 is not true: the value is 4 or more: func pick(x: u32) -> u32 => table[x as u32#4]
```

What is checked is what the cast gives: `x to u32#4` keeps the low 32 bits of a `u64`, and those have to be below 4. A cast in a function, a generic's instance or an inline function is checked wherever the tests reach it, in any module of the program. A constant outside the range is an error before any test runs. A cast of one pointer to another, such as one to a `*[4]u32#4`, is not checked: it takes what is in the memory on trust.

<!-- spec:begin compile -->

```ents
data table = [10:u32, 20, 30, 40]

func pick(x: u32) -> u32 => table[x as u32#4]
func low(x: u64) -> u32#4 => x to u32#4

test "casts that are true" {
  assert pick(3) == 40
  assert low(4294967298) == 2      // the low 32 bits are 2
}
```

```ents
func over() -> u32#4 => 9 as u32#4
func cut() -> u32#4 => (4294967299:u64) to u32#4      // the low 32 bits are 3
```

```errors
cannot cast 9 to u32#4: it is 9, not below 4
```

<!-- spec:end -->

**One test alone.** `--only "<name>"` runs one test, by its name as the report prints it, or the tests of a group, by the group's: `encantis test area.ents --only "rectangles > one row"`, `encantis test area.ents --only "rectangles"`. The rest of the module is as ever, and the tests that run share its one instance. So a test that passes after the others and fails alone depends on what one of them left:

```text
$ encantis test area.ents --only "the tests share one instance of the module"
  FAIL: the tests share one instance of the module
         area.ents:25: assert calls == 3

0 passed, 1 failed
```

Given more than once, it runs the tests of each name. Of a directory's files, those that have none of the tests are left out. A name that no test has is an error, with the names that are near it, and the exit status is 1:

```text
$ encantis test area.ents --only "one rows"
Error: no test is named 'one rows'. Near it:
  rectangles > one row
  rectangles > no rows
```

### 12.6 The Test Host

Tests run without the program's host. `encantis test` gives each import of the module a stand-in:

- WASI (`wasi_snapshot_preview1`): `fd_write` to file descriptor 1 or 2 writes each buffer to the standard output or error of `encantis test`, stores the number of bytes written in the cell its last argument points to, and returns 0; to any other descriptor it writes nothing, leaves the count cell as it was, and returns 8 (`EBADF`). `fd_read` from 0 stores 0 in its count cell and returns 0 (the end of input); from any other descriptor it leaves the cell and returns 8. `proc_exit` fails the test, and every other WASI function returns 52 (`ENOSYS`). As under any WASI host, the module has to export its memory (`export memory`, [7.2](#72-exports)), or a WASI call fails the test. What a test writes appears where it is written, among the report's lines, before the `pass:` or `FAIL:` line of the test that wrote it; the `--json` line does not record it.
- Any other imported function throws when it is called, which fails the test that called it. The functions that do not reach it are tested as usual.
- An imported global is the zero of its type: 0 for a number, none for an optional.

In the test build each test that is run, one with a name that holds no tests, is a function exported as `test:` followed by its name: the names of its groups and its own joined by `__`, with each character that is not an ASCII letter, an ASCII digit or `_` replaced by `_`. A character is a code point, so `é`, `😀` and the Arabic digit `٣` are one `_` each. The test `rectangles > one row` of [12.5](#125-running-tests) is exported as `test:rectangles__one_row`. A test needs a name (above); a test whose name is empty, `test "" { ... }`, is an error (`a test's name is empty: give it one`), so that no test is left out of the build with nothing said. A group is not exported, so a group and a test beside it can share a name. Two tests exported under one name are an error at the second, whether their names are the same or become the same this way (`tests "a b" and "a_b" are both exported as 'test:a_b' in the test build: give each test a name of its own`). A build of the tests of several files, which the compiler's library makes (`programToWatWithTests` given several files), exports a test whose export name a test of an earlier file has with its file's name too, its characters replaced the same way: `test:lib_ents:t` for the test `t` of `lib.ents`. As any error in a test, these are reported where the tests are checked, by `encantis check` and `encantis test`, and not by `encantis compile`. The exports of the tests come in the order the tests run, so a host can run the tests itself: it calls each export whose name begins with `test:`, in turn.

No export of the module begins with `test:` ([7.2](#72-exports)). In the WAT, each test's function, and each function the test declares and each function and global it imports from the host, has a name of the test's own, which no declaration of the module or of another test can have. A function or a global a test imports from another source module is that module's, in the program once whatever names the tests give it. So the module names its functions and exports as it likes, and each test what it declares and imports: a function `test_xor` and an export `"test_and"` stand beside the tests `"xor"` and `"and"`, and two tests each import the host's `f` (as `host_f`, since a test takes no name of the module, [12.4](#124-declarations-in-a-test)) and `level` beside the module's function `f`:

<!-- spec:begin compile -->

```ents
export func test_xor(a: u32, b: u32) -> u32 => a ^ b
export "test_and" func both(a: u32, b: u32) -> u32 => a & b
export func f() -> u32 => 1

test "xor" {
  assert test_xor(5, 3) == 6
}
test "and" {
  assert both(5, 3) == 1
}
test "imports" {
  import "env" "f" func host_f() -> u32
  import "env" "level" global level: u32
  assert level == 0
}
test "a group's imports" {
  import "env" "f" func host_f() -> u32
  import "env" "level" global level: u32
  test "seen by its tests" { assert level == 0 }
}
```

```ents
test "a b" { assert true }
test "a_b" { assert true }
test "rectangles" {
  test "one row" { assert true }
}
test "rectangles__one_row" { assert true }
test "rectangles" { assert true }
test "" { assert false }
test "group" {
  test "" { assert false }
}
```

```errors
tests "a b" and "a_b" are both exported as 'test:a_b' in the test build: give each test a name of its own
tests "rectangles > one row" and "rectangles__one_row" are both exported as 'test:rectangles__one_row' in the test build: give each test a name of its own
a test's name is empty: give it one
a test's name is empty: give it one
```

<!-- spec:end -->

The names of the tests are checked after the export names of the module and before any body, as the passes listed in [Examples](#examples) say:

<!-- spec:begin compile -->

```ents
func f() -> u32 => true
test "a" { assert true }
test "a" { assert true }
export "test:x" func g() -> u32 => 1
export "h" func h() -> u32 => 1
export "h" func k() -> u32 => 1
```

```errors
export name 'test:x' begins with 'test:'
export name 'h' is used twice
tests "a" and "a" are both exported as 'test:a'
cannot assign bool to u32
```

<!-- spec:end -->

A test that holds neither statements nor tests, `test "todo" {}` or one that only declares, passes: nothing in it fails. A test that fails by a trap is reported with what the engine says of it, `RuntimeError: Division by zero` under its `FAIL:` line ([12.5](#125-running-tests)).

<!-- spec:begin compile -->

```ents
test "todo" {}

test "only declares" {
  func helper() -> u32 => 1
}
```

<!-- spec:end -->

---

## 13. The Library

The directory `lib/` holds modules written in Encantis for what most programs need: text input and output over WASI, parsing bytes, a bump allocator, and containers. They are source files: a program imports what it uses of them by relative path and name ([7.1](#71-imports)), or copies a file next to its own. [`lib/README.md`](../lib/README.md) and the comments of each file give more detail.

### 13.1 Importing a Library Module

A program in a directory beside `lib/`, which reads numbers one to a line and gives their median:

<!-- spec:begin compile -->

```ents
import "../lib/stack" ("mark" "reset")
import "../lib/vec" ("Vec" "vec" "push" "items_mut")
import "../lib/sort" ("sort")
import "../lib/text" ("next_line" "parse_u64")

func ascending(a: u64, b: u64) -> bool => a < b

// The median of the numbers in text, one to a line; a line without one is skipped
export func median(text: []u8) -> u64 {
  let scope = mark()
  defer reset(scope)
  let xs = vec(u64, 16)
  let rest = text
  while rest.len > 0 {
    let (line:, rest: after) = next_line(rest)
    let (value:, ok:) = parse_u64(line)
    if ok { xs.push(value) }
    rest = after
  }
  let sorted = xs.items_mut()
  sorted.sort(ascending)
  return sorted[sorted.len / 2] ?? 0
}

test "the median of three numbers" {
  assert median("40\n7\nnone\n12\n") == 12
  assert median("") == 0
}
```

<!-- spec:end -->

Each import names the module by its path from the importing file, without `.ents`, and lists what it uses by the names the module exports, in quotes, generics and generic types ([8.8](#88-generics-across-modules)) included. Each of the library's generics is compiled once for each type it is used with: `vec(u64, 16)` and `xs.push(value)` are a `vec` and a `push` for `u64`, and `sorted.sort(ascending)` a `sort` that calls `ascending` directly. `let scope = mark()` and `defer reset(scope)` free what the function allocates on the stack, on every way out of it.

What a program gets of a library module: a generic is in the program only for the types it is used with, so a container costs what the same code written for one type would. The ordinary functions and the data of an imported module are in the program whether it uses them or not, as for any module: `stack.ents` brings its 256 KiB stack (zeros, which take no bytes in the `.wasm` file, [9.0](#90-data-layout)) and five functions, which `vec.ents`, `set.ents`, `map.ents` and `sort.ents` all import; `set.ents` brings its twelve `hash` and `eq` functions, and `map.ents` those too. `fixedvec.ents`, `ring.ents` and `bits.ents` hold generics only and import nothing. A module's tests are never part of a program that imports it.

### 13.2 `io`: Input and Output over WASI

For programs that a WASI host runs, such as `encantis run`. The program exports its memory (`export memory`), which WASI reads and writes. Nothing allocates: input goes into a buffer the program gives, and output is written from the slices given.

| Function | What it does |
|---|---|
| `read_all(buf: []mut u8) -> []u8` | Reads standard input into `buf`, until its end or until `buf` is full, and returns the part filled |
| `print(s: []u8)` | Writes `s` to standard output |
| `println(s: []u8)` | Writes `s` and a newline |
| `print_u64(n: u64)`, `print_i64(n: i64)` | Writes `n` in decimal (with `-` when negative) and a newline |

`io` is built on [`lib/wasi.ents`](../lib/wasi.ents), which wraps each WASI call it uses once: a function that takes slices and returns what the call wrote back beside WASI's error code, a `u16` that is 0 for none. The `iovec`s WASI reads are `extern` structs ([C Layout](#c-layout-extern)), and the count it writes back goes into a `data` cell, read only when the call succeeded. A program that needs more of WASI imports these, or wraps another call the same way.

| Function | What it does |
|---|---|
| `read(fd: u32, buf: []mut u8) -> (n: u32, err: u16)` | Reads from `fd` into `buf`: how many bytes, 0 at the end of the input |
| `write(fd: u32, bytes: []u8) -> (n: u32, err: u16)` | Writes `bytes` to `fd`: how many were written, which may be fewer |
| `exit(code: u32)` | Ends the program with an exit code |

<!-- spec:begin compile -->

```ents
import "../lib/io" ("read_all" "print_u64")
import "../lib/text" ("next_line" "parse_u64")

export memory

data input = mut [0:u8; 65536]

// The sum of the numbers in text, one to a line
func total(text: []u8) -> (sum: u64) {
  sum = 0
  let rest = text
  while rest.len > 0 {
    let (line:, rest: after) = next_line(rest)
    let (value:) = parse_u64(line)
    sum += value
    rest = after
  }
}

// Prints the sum of the numbers on standard input
export "_start" func main() {
  print_u64(total(read_all(input)))
}

test "a total of three lines" {
  assert total("12\n30\n\n") == 42
}
```

<!-- spec:end -->

`printf '1\n2\n39\n' | encantis run sum.ents` prints `42`.

### 13.3 `text`: Parsing Bytes

Results are slices of the input; nothing is copied.

| Function | What it does |
|---|---|
| `eq(a: []u8, b: []u8) -> bool` | Whether `a` and `b` hold the same bytes |
| `starts_with(s: []u8, prefix: []u8) -> bool` | Whether `s` begins with `prefix` |
| `index_of(s: []u8, c: u8) -> u32` | The index of the first `c` in `s`, or `s.len` when there is none |
| `split_once(s: []u8, c: u8) -> (head: []u8, rest: []u8)` | The part before the first `c`, and the part after it (empty when there is no `c`) |
| `next_line(s: []u8) -> (line: []u8, rest: []u8)` | The first line, without its `\n`, and what follows it; a last line with no `\n` is a line |
| `skip_spaces(s: []u8) -> []u8` | `s` without its leading spaces |
| `parse_u64(s: []u8) -> (value: u64, rest: []u8, ok: bool)` | The decimal number at the start of `s`, after any spaces; what follows it; whether there were digits (`value` is 0 when there were none) |
| `parse_i64(s: []u8) -> (value: i64, rest: []u8, ok: bool)` | The same, with an optional `-` or `+` |

### 13.4 `stack`: A Bump Allocator

A stack of 256 KiB in the module's memory. Allocating moves its top up; nothing is freed one allocation at a time. A scope takes a mark and resets to it, and `defer` ties the reset to every way out of the scope: `let scope = mark()`, then `defer reset(scope)`. Scopes nest. A result that must outlive a scope is allocated before the scope starts.

| Function | What it does |
|---|---|
| `mark() -> u32` | The top of the stack, as an address |
| `reset(m: u32)` | Frees everything allocated since the mark `m` was taken. Traps for an address below the stack, which no mark is, and for one above the top: no mark either, or one whose memory is freed already, as the mark of an inner scope is once an outer one is reset |
| `alloc(n: u32) -> u32` | The address of `n` bytes, a multiple of 8 wherever the stack starts (data laid out before it, such as a `*[!]T`, can leave its start at any address). Traps when they do not fit in the room left, for any `n`: an `n` near 2^32 traps too, and the stack is left as it was, but for the padding to 8 |
| `zeroed(n: u32) -> u32` | The same, the bytes set to zero |
| `alloc_one(comptime T: type) -> *mut T`, `zeroed_one(comptime T: type) -> *mut T` | Room for one `T`, as `alloc(sizeof(T))` or `zeroed(sizeof(T))`: `zeroed_one([4]i32)` is four zeros. Inline ([3.5](#35-inlining)), so a call is the call of `alloc` or `zeroed` |
| `alloc_n(comptime T: type, n: u32) -> []mut T`, `zeroed_n(comptime T: type, n: u32) -> []mut T` | Room for `n` of them, as a slice. Traps when they do not fit, also when their bytes are more than a `u32` counts |
| `extend(n: u32) -> u32` | `n` more bytes right after the top, not aligned: grows the topmost allocation in place. Traps when they do not fit, as `alloc` does |
| `checks_on() -> u32` | For tests: turns the checks below on, and gives the mark |
| `all_freed(start: u32)` | For tests: asserts that the top is back at the mark `start` |

What `alloc` and `alloc_n` give is not written yet, and holds what was there before. To start from zeros, call `zeroed_one(T)` or `zeroed_n(T, n)` rather than fill what `alloc_one` gave: the fill is then in the program once, in `zeroed`, and not at each place. The address that `alloc` gives is a number, to cast to the pointer it is used as, `alloc(n) as [*]mut u8`.

<!-- spec:begin compile -->

```ents
// beside lib/
import "./lib/stack" ("mark" "reset" "zeroed_one" "alloc_n")

// The bits set at each of the four low places, over all of the bytes
func count(bits: []u8) -> [4]u32 {
  let scope = mark()
  defer reset(scope)
  let c = zeroed_one([4]u32)
  for u in bits {
    for b in 4 {
      c[b] += (u >> b) & 1
    }
  }
  return c.*
}

test "counts" {
  let scope = mark()
  defer reset(scope)
  let bytes = alloc_n(u8, 3)       // a []mut u8 of 3
  bytes[..] = 5
  let c = count(bytes)
  assert c[0] == 3 && c[1] == 0 && c[2] == 3
}
```

<!-- spec:end -->

A program that needs a larger stack copies the file and makes its `space` larger, keeping its length a multiple of 8.

`n` is checked against the room left, the length of the stack less its top, which does not wrap, since the top is never past the end; the top plus `n` could. A size that a caller works out, such as a count times `sizeof(T)`, can wrap before `alloc` sees it: `alloc` then gets the wrapped size, which may fit, so it is for the caller to check the count, as `alloc_n` and `zeroed_n` do. The containers of the library do: `vec(u64, 0x20000000)`, whose 2^32 bytes a `u32` does not count, traps, as does a `push` that would double its storage past that, and so does a set or a map whose table, 2^`bits` slots times the size of a slot, would be 2^32 bytes or more, or whose `bits` is 32 or more.

#### Checking a Program's Use of the Stack

Freed memory keeps what it held until it is allocated again, so a program that reads it often seems to work. After `checks_on()`, the free part of the stack is filled with junk, and `reset` fills what it frees, so that such a read finds junk. `all_freed(start)`, deferred, fails the test on every way out of it if something it called left a scope open. A test writes both in two lines:

<!-- spec:begin compile -->

```ents
// beside lib/
import "./lib/stack" ("mark" "reset" "alloc" "checks_on" "all_freed")

// A pointer to freed memory: a mistake.
func half(x: f32) -> *f32 {
  let scope = mark()
  defer reset(scope)
  let p = alloc(4) as *mut f32
  p.* = x * 0.5
  return p
}

test "half" {
  let start = checks_on()
  defer all_freed(start)
  assert half(3.0).* == 1.5      // fails: it is NaN. Without checks_on it passes
}
```

<!-- spec:end -->

The checks stay on to the last test of the file, whose tests share one instance ([12.3](#123-groups)). A test that takes a scope of its own writes `let scope = checks_on()` in place of `let scope = mark()`. For a scope left open the report has the test's name and the line `assert mark() == start` of `lib/stack.ents`.

The junk is the byte `0xF0` at each even address and `0x7F` at each odd one. At an address that is a multiple of its size, a type reads it as:

| Type | Reads |
|---|---|
| `u32`, `i32`, a pointer, a slice's length | `0x7FF07FF0`, 2,146,467,824: past the end of a memory below 2 GB, as an address and as a length or an index, also where it is compared as a signed number. As the index of a `[*]T`, which nothing checks, it is past the end too, or, for elements of 2, 4 or 8 bytes, wraps to 2, 4 or 8 MB before the pointer, which is outside memory unless the pointer is higher than that |
| `f32`, `f64` | NaN, which every `==` is false of |
| `u64`, `i64` | `0x7FF07FF07FF07FF0`, about 9.2 × 10^18 |
| `u16`, `i16` | `0x7FF0`, 32,752 |
| `u8`, `i8` | 240 or 127, -16 or 127 |
| `bool` | a byte that is neither 0 nor 1 |

The checks find only what a test runs, and only while the memory is free. They can't see a read of memory that was freed and allocated again, which holds new, valid data; a write to freed memory; or a read whose junk changes nothing the test asserts. A trap runs no deferred call, so a test that traps leaves on the stack what it took, and the next one takes a `start` of its own.

A release build of a program that only tests with them is the build without them: `checks_on` and `all_freed` are inline functions ([3.5](#35-inlining)), which emit nothing where they aren't called, and the optimizer drops what `reset` does for them, as nothing turns it on. The default build has about 75 bytes of it.

### 13.5 `vec`: A Growable Array

`Vec(T)` is `(ptr: [*]mut T, len: u32, cap: u32)`, on the stack of `stack.ents`. It is used through the `*mut Vec(T)` that `vec` returns, and its functions are called as methods ([4.9](#49-method-call-syntax)): `v.push(x)`, `v.len`.

| Function | What it does |
|---|---|
| `vec(comptime T: type, cap: u32) -> *mut Vec(T)` | An empty Vec with room for `cap` elements (at least one) |
| `push(comptime T: type, v: *mut Vec(T), x: T)` | Adds `x` at the end. When it is full, one at the top of the stack grows in place; any other is copied to storage twice its size |
| `reserve(comptime T: type, v: *mut Vec(T), n: u32)` | Makes room for `n` more elements, so that the next `n` are pushed without allocating. Where there is less, it allocates just that much, in place or by copying |
| `push_within(comptime T: type, v: *mut Vec(T), x: T) -> bool` | Adds `x` at the end if there is room, and never allocates; false, with nothing changed, when it is full |
| `pop(comptime T: type, v: *mut Vec(T)) -> T` | Takes the last element off. Traps when there is none |
| `last(comptime T: type, v: *Vec(T)) -> T` | The last element. Traps when there is none |
| `items(comptime T: type, v: *Vec(T)) -> []T` | The elements, valid until the next push or reserve, which may move them |
| `items_mut(comptime T: type, v: *mut Vec(T)) -> []mut T` | The same, to change in place |
| `clear(comptime T: type, v: *mut Vec(T))` | Empties it and keeps its storage |

What a `push` or a `reserve` allocates is in the innermost open scope of the stack ([13.4](#134-stack-a-bump-allocator)), and is freed with it. So a Vec of an outer scope needs its room before the mark of a scope it is pushed in: `v.reserve(n)`, then `mark()`, then `assert v.push_within(x)`, which traps where the room was not enough and never allocates.

An element type that is a fixed array lies in place ([Nesting](#nesting)): a `Vec([3]i32)` holds rows of three, 12 bytes each, and pushes a `[3]i32`.

### 13.6 `fixedvec`, `ring`, `bits` and `fixedalloc`: Fixed Capacity

Containers whose capacity is part of their type, a comptime value parameter ([8.7](#87-comptime-value-parameters)). Every index into them is proven by the capacity, so each load and store is a plain one, with no check. They are laid out where the program likes: in `data`, or on the stack with `fixedalloc.ents`.

| Function | What it does |
|---|---|
| `FixedVec(comptime n: u32, comptime T: type) -> type` | `(len: u32#(n + 1), buf: *mut [n]T)`: at most `n` elements, never grown or copied |
| `v.push(x) -> bool` | Adds `x` at the end; false, with nothing changed, when it is full |
| `v.pop() -> T`, `v.last() -> T` | The last element, taken off or not. Traps when there is none |
| `v.items() -> []T`, `v.items_mut() -> []mut T`, `v.clear()`, `v.full() -> bool` | As for a Vec; whether it is full |
| `Ring(comptime n: u32#2147483649, comptime T: type) -> type` | `(head: u32#n, count: u32, items: *mut [n]T)`: the last `n` elements of a stream |
| `r.push(x)` | Adds `x` after the newest; when the ring is full, in the oldest one's place |
| `r.oldest(i: u32#n) -> T`, `r.newest() -> T`, `r.count`, `r.clear()` | The `i`-th oldest; the newest (traps when there is none); how many it holds; empties it |
| `b.set_bit(i)`, `b.clear_bit(i)`, `b.has_bit(i) -> bool`, `b.count_bits() -> u32` | A bitset over a `*mut [w]u32` (`*[w]u32` to read), such as `data seen = mut [0:u32; 4]`: bit `i` is a `u32#(w * 32)` |
| `fixedvec(comptime n: u32, comptime T: type) -> *mut FixedVec(n, T)`, `ring(comptime n: u32, comptime T: type) -> *mut Ring(n, T)` | In `fixedalloc.ents`: an empty one, its header and its `n` elements in one allocation on the stack, the elements at a multiple of 8 |

The functions of the first two take `comptime n: u32, comptime T: type` before the container, and those of `bits.ents` take `comptime w: u32`. `FixedVec` and `Ring` can also be laid out in `data`: `data cells = mut [0:u32; 8]` and `data v: *mut FixedVec(8, u32) = mut (0, cells)`. `fixedvec.ents` and `vec.ents` both name their functions `push`, `pop` and so on, and a generic function's name is unique in its module ([8.1](#81-compile-time-parameters)), so a program that uses both renames one on import: `"push" func fixed_push(comptime n: u32, comptime T: type, v: *mut FixedVec(n, T), x: T) -> bool`, called as `v.fixed_push(x)`.

### 13.7 `set` and `map`: Hashing

`Set(K, hash, eq)` and `Map(K, V, hash, eq)` hash with open addressing and double their table when it is half full, on the stack of `stack.ents`.

| Function | What it does |
|---|---|
| `hashset(comptime K: type, bits: u32, comptime hash, comptime eq) -> *mut Set(K, hash, eq)` | An empty set of `2^bits` slots to start with |
| `s.add(k) -> bool` | Adds `k`; true where it was not in the set |
| `s.has(k) -> bool`, `s.count` | Whether `k` is in the set; how many keys it holds |
| `map(comptime K: type, comptime V: type, bits: u32, comptime hash, comptime eq) -> *mut Map(K, V, hash, eq)` | An empty map |
| `m.insert(k, v) -> bool` | Sets `k`'s value; true where `k` is new |
| `m.lookup(k) -> ?*mut V` | A pointer to `k`'s value, to change in place, or none; valid until the next insert |
| `m.get_or(k, fallback) -> V` | `k`'s value, or `fallback` where it has none |
| `m.count` | How many keys it holds |

`hash: (K) -> u32` and `eq: (K, K) -> bool` are comptime function parameters ([8.6](#86-comptime-function-parameters)) of the set's and the map's type ([Functions in a generic type](#85-generic-types)): the names of the functions that hash a key and compare two, from any module, given once, where the set or the map is made. Every operation on it finds them in its type and calls them directly, and it cannot be used with another pair: a `*mut Set(u32, hash_u32, eq_u32)` is not a `*mut Set(u32, my_hash, eq_u32)`. Each pair is its own copy of the set's functions. `set.ents` has them for `u32`, `u64`, `i32`, `i64`, `[]u8` and `[]u32`: `hash_u32` and `eq_u32`, and so on, `hash_bytes` and `eq_bytes` for `[]u8`, `hash_words` and `eq_words` for `[]u32`. A function given has the parameter's type exactly: a narrower integer key (`u8`, `u16`) is kept widened, in a set of `u32`, or given a pair of its own (`'hash_u32' is (u32) -> u32, but 'hashset' needs hash: (u8) -> u32`). A key is copied into the set by value: a slice key is the slice, not its bytes, which must stay where they are while the set is used. For a key type of its own, a program writes the two functions and makes the set with them ([8.8](#88-generics-across-modules)):

<!-- spec:begin compile -->

```ents
type Cell = (x: i32, y: i32)

func hash_cell(c: Cell) -> u32 => ((c.x * 73856093) ^ (c.y * 19349663)) as u32
func eq_cell(a: Cell, b: Cell) -> bool => a.x == b.x && a.y == b.y

test "equal cells hash alike" {
  assert eq_cell(Cell(2, 3), Cell(2, 3))
  assert hash_cell(Cell(2, 3)) == hash_cell(Cell(2, 3))
}
```

<!-- spec:end -->

With the set of `set.ents` imported, `let seen = hashset(Cell, 4, hash_cell, eq_cell)` makes a set of cells, `seen.add(c)` adds one and `seen.has(c)` looks one up.

### 13.8 `sort`: Sorting

| Function | What it does |
|---|---|
| `sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool)` | Sorts `xs` in place, stably: `before(a, b)` says that `a` comes first. Its scratch space is on the stack, freed before it returns |
| `is_sorted(comptime T: type, xs: []T, comptime before: (T, T) -> bool) -> bool` | Whether `xs` is sorted |
| `lower_bound(comptime T: type, xs: []T, x: T, comptime before: (T, T) -> bool) -> u32` | Where `x` goes in sorted `xs`: the first index whose element does not come before `x` |

`before` is a comptime function parameter ([8.6](#86-comptime-function-parameters)): the name of a function declared at module level, in any module, or of a function a test imports, given in that test; never a nested function ([Nested Functions](#nested-functions)). Each comparator is its own copy of `sort`, which calls it directly.

Complete programs that use the library are [`examples/aoc/day1.ents`](../examples/aoc/day1.ents), a WASI program for `encantis run`, and [`examples/containers/main.ents`](../examples/containers/main.ents), which uses the Vec, Set, Map and sort with a key type of its own; [`examples/containers/fixed.ents`](../examples/containers/fixed.ents) uses the containers of a fixed capacity.

---

## 14. Examples

Small programs that use the features of the earlier chapters together. Each one compiles, and its `test` blocks show what it computes.

### 14.1 Hello, World

A program for a WASI host, run with `encantis run hello.ents`:

<!-- spec:begin compile -->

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
  greet("World")
}
```

<!-- spec:end -->

WASI's `fd_write` takes a list of byte ranges, each an address and a length in memory, which is how a `[][]u8` is laid out; `&["Hello, ", name, "!\n"]` lays out such a list, of three slices: `"Hello, "`, `name` and `"!\n"` ([Literals in Memory](#literals-in-memory)). `written` is a writable cell of memory, a `data`, for the count `fd_write` writes back, and its result, an error code, is dropped. WASI reads the module's memory, so the program exports it. `_start` is the function a WASI host runs.

For a JavaScript host the program imports a function of its own and exports what the host calls:

<!-- spec:begin compile -->

```ents
import "env" "log" func log(msg: []u8)

export memory

export func main() {
  log("Hello, World!\n")
}
```

<!-- spec:end -->

The slice reaches the host as two numbers, the address and the length of the bytes, which the host reads from the exported memory:

```text
const { instance } = await WebAssembly.instantiateStreaming(fetch("hello.wasm"), {
  env: {
    log: (ptr, len) => console.log(new TextDecoder().decode(
      new Uint8Array(instance.exports.memory.buffer, ptr, len))),
  },
})
instance.exports.main()
```

### 14.2 Fibonacci

<!-- spec:begin compile -->

```ents
// Recursive, with an expression body
export func fib(n: u32) -> u32 => if n < 2 { n } else { fib(n - 1) + fib(n - 2) }

// Iterative: the pair (a, b) steps along the sequence, both at once
export func fib_fast(n: u32) -> (a: u64) {
  a = 0
  let b: u64 = 1
  for _ in n {
    (a, b) = (b, a + b)
  }
}

test "the two agree" {
  assert fib(10) == 55
  assert fib_fast(10) == 55
  assert fib_fast(90) == 2880067194370816120
}
```

<!-- spec:end -->

`fib_fast` names its result `a`: it sets it to zero, and the end of the body returns it ([3.4](#34-functions)). The body does not read the loop's counter, so it is written `_`. `(a, b) = (b, a + b)` reads the whole tuple before it assigns either variable ([4.5](#assigning-several-variables)).

### 14.3 Sum of a Slice

<!-- spec:begin compile -->

```ents
export func sum(xs: []i32) -> (total: i32) {
  total = 0
  for x in xs {
    total += x
  }
}

test "sum" {
  assert sum(&[1, 2, 3]) == 6
  assert sum(&[]) == 0
}
```

<!-- spec:end -->

A loop over a slice reads each element once and needs no bounds check ([5.2](#52-loops)). An array literal written `&` for a slice is laid out in memory ([Array Literals](#array-literals)).

### 14.4 Hex Digits

<!-- spec:begin compile -->

```ents
data digits = "0123456789abcdef"

// The 4 bytes of a word as 8 hex digits
export func to_hex(bytes: *[4]u8, out: *mut [8]u8) {
  for i, b in bytes {
    out[i * 2] = digits[b >> 4]
    out[i * 2 + 1] = digits[b & 15]
  }
}

data word = [0xde:u8, 0xad, 0xbe, 0xef]
data text = mut [0:u8; 8]

test "to_hex" {
  to_hex(word, text)
  assert text[0] == 'd'
  assert text[7] == 'f'
}
```

<!-- spec:end -->

Every index here is proven in range when the program is compiled, so each one is a plain load or store with no check ([Ranged Integers](#ranged-integers)): `i` is the index of a loop over `bytes`, a `*[4]u8`, and is a `u32#4`, so `i * 2 + 1` is below 8, and a `u8` shifted right by 4, or masked with 15, is below 16.

### 14.5 Looking Up a Record

<!-- spec:begin compile -->

```ents
type Planet = (name: []u8, moons: u32)

data planets: *[4]Planet = [("Mercury", 0), ("Venus", 0), ("Earth", 1), ("Mars", 2)]

func same(a: []u8, b: []u8) -> bool {
  return false when a.len != b.len
  let other = b[..a.len]
  for i, c in a {
    return false when c != other[i]
  }
  return true
}

// The planet of that name, or none
func find(name: []u8) -> ?*Planet {
  for &p in planets {
    return p when same(p.name, name)
  }
  return none
}

export func moons(name: []u8) -> u32 => if let p = find(name) { p.moons } else { 0 }

test "a planet is found by name" {
  assert moons("Mars") == 2
  assert moons("Pluto") == 0
  assert find("Venus") != none
}
```

<!-- spec:end -->

`planets` is laid out in the data section: four structs, each a slice and a number. `for &p in planets` gives `p` the address of each, a `*Planet`, and `p.name` reads its field from memory. `find` returns an optional pointer, none (`0`) when no planet has the name, and `if let` gives the plain pointer where there is one ([Optional Types](#optional-types)). In `same`, the return says that `b` is as long as `a`, so `b[..a.len]` is a plain slice and `other[i]` needs no check ([4.7](#47-bounds-checked-indexing)).

### 14.6 Month Names

<!-- spec:begin compile -->

```ents
data months: [][]u8 = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

// Months count from 1; any other number has no name
export func month(m: u32) -> []u8 => months[m - 1] ?? "?"

test "month" {
  assert month(1).len == 3
  assert (month(12)[0] ?? 0) == 'D'
  assert (month(0)[0] ?? 0) == '?'
}
```

<!-- spec:end -->

`m - 1` wraps for `m == 0` to the largest `u32`, which is past the end of `months`, so `??` gives `"?"`.

### 14.7 A Generic Function

<!-- spec:begin compile -->

```ents
// How many elements of xs `keep` says yes to
func count(comptime T: type, xs: []T, comptime keep: (T) -> bool) -> (kept: u32) {
  kept = 0
  for x in xs {
    if keep(x) { kept += 1 }
  }
}

func passing(score: u32) -> bool => score >= 50
func negative(x: i64) -> bool => x < 0

test "one count for each element type and test" {
  let scores: []u32 = &[72, 41, 50, 99]
  assert scores.count(passing) == 3
  assert count(&[-1:i64, 2, -3], negative) == 2
}
```

<!-- spec:end -->

`count` is compiled once for each element type and test function it is called with: `scores.count(passing)` is a `count` for `u32` that calls `passing` directly, with no function table ([8. Generics](#8-generics)). `T` is taken from the arguments, and the first argument can be written as the receiver of a method call ([4.9](#49-method-call-syntax)).

### 14.8 Complete Programs

The directory `examples/` holds larger programs, each built and tested with the compiler:

- [`examples/aoc/day1.ents`](../examples/aoc/day1.ents): a WASI program that reads its input and prints an answer, with the library's `io` and `text` ([The Library](#13-the-library)); `encantis run examples/aoc/day1.ents < input.txt`.
- [`examples/calc/calc.ents`](../examples/calc/calc.ents): a compiler. It reads an expression and writes a wasm module that computes it, `echo "(a + b) * 2" | encantis run examples/calc/calc.ents > calc.wasm`: [`lexer.ents`](../examples/calc/lexer.ents), whose tokens are an enum it exports, a parser that emits code as it reads, and [`wasm.ents`](../examples/calc/wasm.ents), which writes the binary format into a `Vec(u8)`.
- [`examples/containers/main.ents`](../examples/containers/main.ents): the library's Vec, Set, Map and sort used with a struct type of the program's own.
- [`examples/data/mesher/mesher.ents`](../examples/data/mesher/mesher.ents): a greedy mesher for a chunk of 16×16×16 blocks, a grid with neighbours laid out as nested arrays.
- [`examples/generics/`](../examples/generics): generic functions and types, method calls and comptime function and value parameters.
- [`examples/browser/lantern.ents`](../examples/browser/lantern.ents): a browser game that imports nothing. Each frame the page calls its exported `frame()`, and it leaves drawing and sound commands in its memory for the page to play.
- [`examples/crypto/`](../examples/crypto): hashes, a permutation, signatures and encodings (SHA-256, BLAKE2b, xxHash, Gimli, Ed25519, base64url and others), written with fixed arrays, wide integers and memory.

---

## 15. Future Additions

Features under consideration for later versions of Encantis. None of them is implemented: the syntax of each is a syntax error, and its examples are not working code. The features designed in the earlier chapters but not implemented (generic enums, function values, struct patterns and others) are described where they belong and listed in [Implementation Status](#implementation-status).

### 15.1 SIMD Support

**Not implemented:** there is no `v128` type, and the compiler writes no SIMD instruction ([11](#11-webassembly-reference)).

Access to WebAssembly's 128-bit vector operations:

```ents
let a: v128 = v128_load(ptr)
let b: v128 = v128_load(ptr + 16)
let sum = i32x4_add(a, b)

// Potential syntax for vector literals
let mask: v128 = (0xff:u8, 0xff:u8, 0:u8, 0:u8, ...)
```

**Why:** WebAssembly has SIMD over `v128` values. Crypto, hashing, image processing and numerical code can run several times faster with it: xxHash and Gimli both have vectorized variants that outperform their scalar forms.

### 15.2 Comptime Evaluation

**Not implemented:** `comptime expr` is a syntax error, which keeps the syntax for this.

Generic functions and generic types take types, functions and numbers at compile time ([8. Generics](#8-generics)). The same prefix is meant to carry more: `comptime expr` anywhere, evaluated when the program is compiled, an error if it can't be. A function called that way runs when the program is compiled, and what it gives is laid out as data:

```text
// Compile-time function execution
func fill_crc(out: *mut [256]u32) {
  for i in 256 {
    out[i] = crc_byte(i)
  }
}

data crc = comptime fill_crc      // laid out in the data section: a *[256]u32
```

The plan is to compile such a function and run it, as the module itself would run it, so that what it computes when compiled is exactly what it would compute when the program runs. Compile-time control flow that picks a type (a generic type with a block body) and a compile-time `for` would follow.

**Why:** Compile-time values remove the last reasons to duplicate a function. Compile-time execution computes lookup tables, buffer sizes and constants when the program is compiled, so they cost nothing when it runs, and complex initialization needs no start-up code.

### 15.3 Module System

**Not implemented:** `module` and `use` are syntax errors.

Source modules ([7.1](#71-imports)) import what another file exports, its types too, by path and name. A module system would name modules, and import a module whole:

```ents
// In math/vector.ents
module math.vector

export type Vec3 = (x: f32, y: f32, z: f32)
export func dot(a: Vec3, b: Vec3) -> f32 => ...

// In main.ents
use math.vector (Vec3, dot)
// or
use math.vector as vec
```

**Why:** Larger projects split their code across files, and listing each name that a file takes from another is what that costs without one.

### 15.4 Operator Overloading via Method Calls

**Not implemented:** a function cannot be named by an operator.

Operators could stand for function calls, so that a type of the program's own supports the standard operators through ordinary function declarations:

```ents
type Vec2 = (x: f64, y: f64)

func +(a: Vec2, b: Vec2) -> Vec2 =>
  Vec2(a.x + b.x, a.y + b.y)

func *(v: Vec2, s: f64) -> Vec2 =>
  Vec2(v.x * s, v.y * s)

// would then be
let result = (a + b) * 2.0
```

A name is one function ([One Function per Name](#one-function-per-name)), so one operator would have one implementation, or an operator would need a rule of its own for choosing among several by the operand types, which the language has dropped for functions.

**Why:** It would unify operators with method-call syntax ([4.9](#49-method-call-syntax)), and allow expressive numeric and container types; how it would choose among types is open.

### 15.5 Closures

**Implemented: functions that capture without escaping.** A function declared in a body captures the variables of the function around it ([Nested Functions](#nested-functions)), with no memory, table or environment: it never outlives that function, since it is never a value. It is only called, where its name is seen: it is not given for a comptime function parameter either, so a generic's instance is the same function whoever calls it, and a comparator for `sort` is declared at module level.

**Not planned:** closures that escape: a function value that holds captured variables, stored, returned or passed at run time ([#167](https://github.com/creationix/encantis/issues/167)). Function values, which they would build on, are not planned either ([Function Types and Pointers](#function-types-and-pointers)). Encantis has no lambda syntax; a nested function is declared with `func` and passed by name.

What follows is about closures that escape. A plain function value would be an index into the function table ([Function Types and Pointers](#function-types-and-pointers)); a closure would carry state as well:

```ents
func make_counter(start: i32) -> () -> i32 {
  let count = start
  return || {
    count += 1
    return count
  }
}

func map(arr: []i32, f: i32 -> i32) -> []i32 {
  // With closures, f could capture external state
}

// Usage
let counter = make_counter(0)
counter()  // 1
counter()  // 2
```

**A possible implementation:**

- A function that captures nothing would be a plain table index, at no cost.
- A function that captures would be "fat": a struct of a function pointer and an environment pointer.
- The compiler would generate an environment struct for the captured variables.
- The callee would receive the environment as an implicit parameter.

**Design questions:**

- Syntax: a nested function given as a value by its name, or a form written in place? (There is no lambda: `|| expr` and `|x| expr` are syntax errors that say to declare a nested function.)
- Capture semantics: by-value (copy) or by-reference (requires lifetime tracking)? A nested function shares its function's variables by reference, which is sound only because it cannot escape.
- Should closure types be distinct from function types, or unified with automatic coercion?

**Why:** Closures allow functional patterns (map, filter and reduce with the logic written in place), callbacks with context, and remove the boilerplate of passing an environment by hand. Engines with WebAssembly's garbage collection could hold closure environments without manual memory allocation, though the compiler targets WebAssembly 2.0, which has none ([11](#11-webassembly-reference)).
