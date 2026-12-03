# Open questions for the new compiler

The known bugs of the reference, the open `bug` and `question for humans` issues and the open decisions of #290, gathered for the owner to answer in batches (issue #293, sections 2 and 8). Until a question is answered, the new compiler does what the reference describes as intended, and where the reference does not say, it reports an error that names the question. Each answer becomes a spec block, and the entry here says so.


Gathered 3 December 2026 from `docs/encantis.md` at commit `e46653b` (13,129 lines) and from GitHub issues of creationix/encantis (read via `gh api` REST; nothing posted).

## 1. Known bugs written into the reference (`docs/encantis.md`)

**Counts.** The exact phrase "(a known bug)" occurs 52 times (the figure #290 quotes). Case-insensitive "known bug" / "known bugs" occurs 80 times on 70 lines. All 70 lines are listed below. Four of them only point at bugs described elsewhere (3251, 5020, 12297, 12298). Splitting the lines that name several bugs leaves **82 bug statements**. Two pairs among them describe the same bug twice (11208 = 12674, and 1724 = 12028), so there are **about 80 distinct bugs**. The other wordings ("known bugs", "a known bug:", "Known bug:" callouts) cover what the exact phrase misses.

**Issue numbers.** The reference cites **no** issue number next to any known bug. The only issue number in the whole file is `#167`, in 15.5 Closures. The "Issue" given for each entry below is the open `bug` issue whose title and repro match. I made each match by comparing titles and repros; none of them is a citation in the reference. "Q#" is a related `question for humans` issue.

Notation: `L<line>` · section path · behaviour · issue.

### Front matter: About This Reference

- **L45** · About This Reference / Examples · After some errors the checker adds a second, misleading error at the same place (e.g. `cannot assign i32 to u32` after `unknown identifier 'n'` in a function returning `u32`); the text says "known bugs" (plural). · #112 (same family: #88, #101, #117, #126, #131, #274)
- **L67 (a)** · About This Reference / Tools · `encantis run` silently does nothing for a module without `_start`, and prints a stack trace for one that does not export `memory`. · #109
- **L67 (b)** · Tools · `fmt` prints `[]?[]T` as `[] ? []T`. · #42
- **L67 (c)** · Tools · `fmt` drops the indentation of an arrow body continued on the next line. · #58
- **L67 (d)** · Tools · `fmt f.ents -o out` formats `f.ents` in place and then fails, reading `-o` as a file. · #44
- **L73** · Tools · Warnings (unused function, builtin shadowed, unverifiable `memset` length, many-pointer export parameter, imported generic types) appear only in the editor and `meta`; `check`, `compile`, `wasm` and `test` never print them. · #64

### Chapter 1: Lexical Structure

- **L200** · 1.2 Identifiers · A non-ASCII letter in a name (`let größe = 1`) is accepted, and the emitted WAT does not assemble. The reference says names are ASCII only. · #45 (#45 itself leaves open whether to refuse or mangle; #290 section 11 says "Identifiers may hold non-ASCII letters (#45)", so the two disagree: **ask**)
- **L430** · 1.5 Literals / Integer Literals · A digit that does not belong to the radix is not an error: the lexer ends the literal early, so `0b102` reads as `0b10` then `2`, and `0o8` as `0` then the name `o8`. · #46
- **L608 (a)** · 1.5 Literals / String Literals · A malformed hex string (an odd number of digits, or one byte's digits split by whitespace) is a syntax error in `data`, but inside a function it lexes as the name `x` followed by a string (`unknown identifier 'x'`). · #46
- **L608 (b)** · String Literals · A comment inside `x"…"` is decoded as hex digits, which gives wrong bytes. · #76
- **L609** · String Literals · A base64 string with a wrong length or wrong padding (`b"A"`) crashes the parser with `Internal parser error: The string contains invalid characters.` and gives no position. · #77
- **L657** · String Literals · A string laid out for a pointer to ranged bytes (`*[3]u8#16`) is not checked against the bound, so an index that the range "proves" can read past the array. · #144
- **L740** · Template Literals · A `}` in a template's static text is a syntax error; it has to be written `\x7D`. · #47
- **L813** · Array Literals · `[]` given for a `[0]T` value works in a typed `let` or an assignment. As an argument or a returned value it is given an address and the module does not validate; as a global's value the compiler stops with an internal error. · #146
- **L878** · Literals in Memory · A tuple or struct literal cell with any run-time part rewrites its constant fields on every evaluation too (an array literal cell does not), so a write to a constant field is lost. · #103

### Chapter 2: Type System

- **L1219** · 2.2 Primitive Types / Ranged Integers · `x + K` on a ranged `u8` or `u16` gives a bound past the type's width (`u8#200 + 100` is a `u8#300`). That bound proves nothing for a `*[256]T`, although the wrapped sum always fits. · #116
- **L1278 (a)** · Ranged Integers ("Assigning") · A plain `u8` is refused for `u8#256` (likewise `u16` for `u16#65536`), although that type holds every value. · #114
- **L1278 (b)** · Ranged Integers ("Assigning") · Unsound: a plain or wider-ranged value of a narrower unsigned type (`u8`, `u8#200`) is accepted for a ranged type it does not fit (`u32#4`), so an index "proven" by it goes unchecked. · #89
- **L1308** · Ranged Integers (narrowing) · A comparison with the constant on the left (`3 == x`, `!=`) narrows nothing, while `x == 3` does. · #120 (Q#195, Q#196 on narrowing scope)
- **L1578** · 2.4 Fixed Arrays (Value Type) / "Lengths" · The 4,294,967,295-byte limit is enforced for arrays only. A larger struct, `(a: [4294967295]u8, b: u8)`, is accepted behind a pointer, and `sizeof` of it gives a module that does not assemble. · #136
- **L1584** · 2.4 Fixed Arrays / "Members" · `.len` of an array literal written in place, `[1, 2].len`, is refused (`no field 'len' on type [2]i32`). · #81 (Q#203 on the type of `.len`/`.wid`)
- **L1659** · 2.5 Pointer Types (members) · `.ptr` of a `*mut [N]T` gives a read-only `[*]T` instead of `[*]mut T`. · #86
- **L1724** · 2.5 Pointer Types / "Null-terminated arrays" · `[!]T` without the `*` is meant to be the same type as `*[!]T`, but `sizeof` and struct fields do not accept it. · #113 (Q#202: refuse `[!]T` without `*`?)
- **L1732** · 2.5 / Optional Types · `?Box(u32)`, an optional of an applied generic type, is a syntax error; the workaround is to name it first. · #87
- **L1737 (a)** · Optional Types · For a computed constant the message prints the operand furthest from zero, not the value (`'==' cannot be applied to ?[]u8 and int(1)` for `1 - 1`). · #115
- **L1737 (b)** · Optional Types · `0 + 0` is accepted as none of an optional slice; only the literal `0` should be. · #115
- **L1864 (a)** · 2.5 / Mutability · `mut` after a fixed array's brackets (`[3]mut u8`, `*[3]mut u8`) is accepted and silently dropped. · #55
- **L1864 (b)** · Mutability · `^T` parses as a type and crashes the compiler (`Missing semantic action for 'BaseType_boundaryPointer'`). · #54
- **L3061** · 2.10 Type Conversions / Every Implicit Conversion · Unsound: a mutable slice or many-pointer (also one made from a `*mut [N]T`) converts to one of another element type (`[]mut u32#4` to `[]mut u32`, `[]mut []mut u8` to `[]mut []u8`), so a write through it can break a range or a const promise. · #90 (Q#201)
- **L3151** · 2.10 / Comptime Literal Promotion · A float constant beyond its type's finite range (`func f() -> f32 => 3.5e38`) passes the check, and the module does not assemble. · #91
- **L3251** · Comptime Literal Promotion · *Cross-reference, not a new bug, but an explicit open design point.* Checking a constant expression by its operand furthest from zero (`2 - 3` accepted as the `u32` 4294967295, `0 - 1` refused) is stated as "not decided"; this line points at the effects listed in Optional Types and Counting. · #118, #115, #137; Q#193
- **L3314** · Comptime Literal Promotion · An untyped integer constant from 2^63 to 2^64−1 is taken as an `i64` and silently becomes negative instead of being refused. · #70
- **L3388 (a)** · 2.10 / Explicit Casts · A function declared with a primitive type's name (`func u32(x: u64) -> u32`) is accepted but can never be called: `u32(x)` is always the cast. · #92
- **L3388 (b)** · Explicit Casts · `Count(x)` for `type Count = u32` is reported as `cannot call non-function type: u32` and then typed `i32`, which adds a misleading `cannot assign i32 to Count`. · #94
- **L3558** · 2.11 Type Names · A type name for a ranged integer (`type Slot = u32#8`) proves nothing as an index; only the range written out (`i: u32#8`) does. · #85

### Chapter 3: Declarations

- **L4371 (a)** · 3.1 Definitions (`def`) · A value written whole in parentheses, `def k = (1 + 2)`, is refused with the tuple message `def cannot contain array/string literals`. · #97 (tuples: #72)
- **L4371 (b)** · 3.1 · A cast as a def's value, `def big = 122 as u32`, is refused with `def value must be a compile-time constant`. · #63 (Q#217)
- **L4371 (c)** · 3.1 · A typed `def` whose value does not fit (`def small: u8 = 300`) is not reported at its declaration. It is reported at each use instead, in that use's pass, and never if the def is unused. · #79
- **L4427** · 3.2 Data Declarations (`data`) · A value-array annotation (`data c: [3]i32 = [...]`) is accepted, and the module does not assemble. · #71 (Q#204)
- **L4428 (a)** · 3.2 · A tuple as an element of an array of numbers in `data` is accepted and laid out as 0. · #287
- **L4428 (b)** · 3.2 · Annotating `data` with a pointer type (`data p: *mut Tally = mut (0, 0)`) makes a cell that holds a pointer, but the cell is left 0 and no `Tally` is laid out. · #80 (Q#204)
- **L4478** · 3.2 (struct elements) · A constructor as the whole value of a `data` (`data origin = Point(1, 2)`) is refused, and each later use of the name then adds a misleading error. · #130 (Q#192)
- **L4829** · 3.4 Functions ("Parameters") · An unnamed parameter is left out of the compiled wasm function: a call that passes it does not assemble, and an exported function loses that parameter. · #106
- **L4830** · 3.4 ("Results") · With partly named results (`-> (a: u32, u32)`), a block body that ends without `return` gives a module that does not assemble. · #98
- **L4913 (a)** · 3.4 (names in a signature) · Two parameters with one name are accepted, and the module does not assemble. · #96
- **L4913 (b)** · 3.4 · Two named results with one name are silently one variable. · #96
- **L4952** · 3.4 ("Returning") · Valid expression bodies that give nothing are refused with `cannot assign () to ()`: `func f() => bump()` where `bump` has no result, an `if` whose branch ends in such a call, and an `if` without `else`. The text says "known bugs". · #78, #148
- **L5020** · 3.4 (`return value`) · *Cross-reference* to the Defer bug at L8551: whether a deferred expression that assigns a result changes the result depends on the exit. · #125 (Q#209, Q#210)
- **L5097 (a)** · 3.4 ("A function has a name") · An anonymous `func(...)` at module level or in a test is accepted and silently dropped, and `export "inc" func(...)` gives a module that does not assemble. · #48 (related: #49, anonymous export reported as an internal parser error)
- **L5097 (b)** · 3.4 · `func Area(w: u32)`, with a capitalised name, parses as an anonymous function whose parameter is the type `Area(w: u32)`, and is reported as `unknown identifier 'w'` instead of "a function's name is lower-case". · #95
- **L5198** · 3.4 / Functions That Share a Name · Given `pick(x: u32#4)` and `pick(x: u64)`, the literal call `pick(3)` should be ambiguous, but the compiler silently calls the unranged one. · #134
- **L6129** · 3.4 / Function Types and Pointers (callout "Not implemented: function values at run time") · Passing a function for a parameter that is not `comptime`, or storing one, is not refused, and the module does not assemble. · #59 (design: Q#167)

### Chapter 4: Expressions & Operators

- **L6362** · 4.1 Arithmetic Operators (callout "Not implemented: saturating arithmetic") · Saturating `+|`, `-|`, `*|` (and their compound forms) parse, but compile as the wrapping `+`, `-`, `*`. · #56
- **L6395** · 4.2 Bitwise Operators · A constant shift whose exact value fits no `i64` (`1 << 64` with nothing to type it) is not refused; it is taken as an `i64` and gives 1. · #133 (Q#227)
- **L6759 (a)** · 4.5 Assignment / Assigning Several Variables · A `set` from a call with more pattern parts than the call has results is accepted, and the extra variables are silently left unchanged. · #102
- **L6759 (b)** · Assigning Several Variables · A pattern shorter than a written-out tuple literal (`set (a, b) = (1, 2, 3)`) is refused (`cannot assign (int(1), int(2), int(3)) to (u32, u32)`), though a shorter pattern should set the first fields. · #119 (Q#223, Q#224)
- **L6874** · 4.6 Pointer Operations / Arithmetic (callout "Known bug: pointer arithmetic is not checked to these rules") · Pointer arithmetic is unrestricted: `+`/`-` on a `*T` or `*[N]T` (`p + 4` on a `*[4]u32` still claims four elements), any other operator (`p * 2`, `p & 7`, `p + q`), and `p - q` is typed as a pointer instead of a number. · #65
- **L6882** · 4.6 / Indexing · `.*` on a `[*]T` or a `*[!]T` is accepted and compiled wrongly: it loads 4 bytes and uses them as an address. · #83 (related: #124)
- **L6959** · 4.6 / Type-Punned Memory Access · A type view (`.u16[i]` etc.) written directly on a slice, on an array held in registers, or on a number passes the checker but compiles wrongly. · #100
- **L7402** · 4.7 Bounds-Checked Indexing / Element Addresses and Writes · `&` of an element of a slice that a call or a `??` computes (`&pick(s)[0]`) passes the checker and crashes codegen with an internal error. · #68
- **L7422** · Element Addresses and Writes · `&"abc"` where a pointer is wanted is refused (`cannot assign *[3]u8 to [3]u8`), though `let p = &"abc"` is the string's `*[3]u8`. · #145 (Q#225)
- **L7659 (a)** · 4.9 Method-Call Syntax · When a parameter hides a function's name (`double: u32`, then `double.double()`), the message `no field 'double' on type u32, and no function 'double' accepts (u32)` should name the parameter. · #123
- **L7659 (b)** · 4.9 · A variable named like a builtin should hide nothing, so `max.max(4)` should call the builtin `max(max, 4)`; it is refused with the same message. · #123

### Chapter 5: Statements & Control Flow

- **L7794** · 5. Statements & Control Flow (intro, "Bodies") · An arrow body's value is not dropped in a `for` loop or in an arrow branch of an `if` used as a statement (`for x in xs => h.push(x)` where `push` returns `bool`), so the module does not validate. `while` and `loop` drop it correctly. · #142
- **L7997** · 5.2 Loops / Counting · A constant count computed with operators takes its range and its sign from the operand furthest from zero, not from its value. `for k in n / 4` (with `def n = 8`) gives `k` the range `u32#8`; `for i in 2 - 3` runs 4,294,967,295 passes with `i: u32#3` and reads past arrays unchecked. · #137 (Q#193, Q#231)
- **L7999** · 5.2 / Counting · A count loop with two variables, `for i, j in n`, is accepted, and the first variable is never set. · #105
- **L8401** · 5.3 Control Statements / `break` and `continue` · `break` or `continue` outside any loop passes the check, and the module does not assemble. · #104
- **L8551** · 5.3 / Defer · A deferred assignment to a named result reaches the caller at some exits only. A bare `return` reads the results before the deferred expressions run; the end of the body reads them after. · #125 (Q#209)

### Chapter 6: Pattern Matching

- **L8765** · 6.1 Pattern Forms · When two parts of a pattern take the same field (`let (y:, b) = q` for `q: (x: i32, y: i32)`), only the last part is set; the other silently keeps its old value. · #132 (Q#223)

### Chapter 7: Modules

- **L9753** · 7.2 Exports / What the host sees · The per-part names of an exported multi-value global (`size_w`, `size_h`) are not checked against the module's other export names, so a clash passes the check and the module fails validation. · #108
- **L9779** · 7.3 Memory Declarations · A load or store through a pointer cast from an integer (`(p as *u32).*`) does not count as a memory use, so a program with no other memory use gets no memory and does not assemble. · #67 (similar: #289, a pointer bound by a match pattern)
- **L9795 (a)** · 7.3 · A dozenal number in a memory declaration (`memory 0d10`) is read wrong. · #53
- **L9795 (b)** · 7.3 · `min <= max <= 65536`, and a minimum large enough for the data, are not checked; the module fails later, when it is assembled or instantiated (`segment is too big`). · #53

### Chapter 9: Memory Model

- **L11208** · 9.0 Data Layout · `alloc` of `lib/stack.ents` rounds its offset into the stack to 8, not the address, so allocations are misaligned whenever the data laid out before the stack (any `*[!]T`, for example) moves its start. · #147
- **L11219** · 9.0 Data Layout · `sizeof data` reads 0 in a program with no data. It should be at least 8, and 0 is the none address. · #111 (Q#218)

### Chapter 10: Builtin Functions

- **L12028** · 10.4 Sizes · `sizeof([!]u8)` is refused as a dynamically sized type, and a struct field written `[!]T` is given no size, although `[!]T` is the 4-byte pointer `*[!]T` (the same bug as L1724). · #113 (Q#202)

### Chapter 11: WebAssembly Reference

- **L12132** · 11.3 Control Flow Instructions (table row `if`/`elif`/`else`) · A chain of about 150 `elif` branches lowers to `if`s nested deeper than wabt reads, so the command line cannot assemble it. · #277 (D41 of #271; the #290 addendum notes that emitting binary directly removes this limit)

### Chapter 12: Tests

- **L12204** · 12.1 Writing a Test · A `return` with a value in a test, which has no result, is accepted: the value is evaluated and dropped. · #128
- **L12267** · 12.3 Groups · Statements written in a group beside its nested tests, and the body of an unnamed `test { ... }`, are checked but never run; they should be run or refused. · #50 (Q#220)
- **L12296** · 12.4 Declarations in a Test · Two scoping bugs (the text says "known bugs"). In the test build a function or `data` declared in a test is what its name means in the whole test, even above its declaration, where the checker resolved the module's. It also leaks into later tests of the file. Where the wasm signatures differ the build mostly does not assemble; where they are the same it silently runs the test's function. · #74, #127, #122
- **L12297** · 12.4 · *Cross-reference only:* none of the bugs above affect a nested function of a test, one that captures the test's variables. · —
- **L12298** · 12.4 · *Cross-reference only:* the bugs above concern calls, not names given for comptime function parameters. · —
- **L12299** · 12.4 · The same scoping bug for imports declared in a test: an import is seen above its declaration and leaks into later tests. It keeps its own signature, so the test build may not assemble, or may call the import in the module function's place. · #74, #261
- **L12525** · 12.6 The Test Host · A test that fails by a trap is reported as `FAIL:` with no reason; only `--json` gives the reason. · #62

### Chapter 13: The Library

- **L12674** · 13.4 `stack`: A Bump Allocator (table row `alloc`) · The alignment bug of L11208 again: the 8 is counted from the start of the stack, not from address 0. · #147
- **L12680** · 13.4 · The library containers do not check size arithmetic that wraps before `alloc` sees it: `vec(u64, 0x20000000)` asks for 0 bytes and its first `push` overwrites the next allocation; a `set`/`map` table of 2^32 bytes wraps likewise; `1 << bits` takes `bits` mod 32. · #262 (Q#242)

## 2. Issue #290: "Rewrite the Encantis compiler in Rust as a native program: brief for a new agent"

Opened by the owner (creationix), 2 December 2026, and still open. It has one comment, the addendum below. The follow-up is **#293, "A fresh Encantis compiler in Rust, designed from first principles: brief for a new agent"** (open, 2 December): #173 calls it "the follow-up to #290 after its first attempt (#294)". #294, a function-for-function port, is a draft kept as a record; the owner judged that it works but is the wrong codebase to keep. This file does not include #293's text.

### 2.1 Section 7, verbatim

> Open decisions:
>
> - 68 open issues labelled "question for humans" (the command above, with that label). Themes: constants and casts (#193, #217); ranges and narrowing (#195, #228 to #231); loops and patterns (#212, #223); results and returns (#207 to #211); pointers and literals in memory (#199 to #204); tests (#220); imports (#216); tooling and docs (#221, #246); the examples (#233 to #236, #239 to #245); the extension (#174, #184, #187).
> - #167: run-time function values (`call_indirect`, 14 decisions).
> - #169 stage 2: generic `Option(T)` and `let ... else`, planned in section 8 of [the enums design](https://github.com/creationix/encantis/blob/claude/research-archive/docs/research/enums/DESIGN.md) (PR #166's branch), with #271's decisions D1 to D38 and their reasons; D39 to D41 (D41: 4.12) are in #271's earlier description, kept in [a comment on #271](https://github.com/creationix/encantis/pull/271#issuecomment-7331536429).
> - #170: memory that survives scopes (`memory.grow`, a second arena), importing types and re-exporting. `let` stays function-scoped (decided); a range loop is not planned.
> - #171: a design review's simplification proposals.
> - #172's remaining parts: the body rules ("P rules" in the archive's `loop-cost/README.md`), a reverse count form.
> - Nested functions: #268's 13 decisions are in its earlier description, kept in [a comment on #268](https://github.com/creationix/encantis/pull/268#issuecomment-7331536036); its rules N1 to N42 and messages E1 to E25, which its code cites, are in [the nested-functions design](https://github.com/creationix/encantis/blob/claude/research-archive/docs/research/nested-functions/DESIGN.md).

### 2.2 Section 11, verbatim

> - **Generic bodies:** hover per instance; with no instance they still need references and rename (#282).
> - **Rename:** shorthand fields (`x:`), fields used by other modules, a name that already means something at a use, test-declared functions (#284).
> - **Positions:** keep byte offsets inside and convert at the edges, including the line:column inside messages (`first declared at 3:9`): 1-based UTF-16 columns for the CLI, 0-based for LSP. Identifiers may hold non-ASCII letters (#45).
> - **Determinism:** same source, same bytes everywhere; no hash-map order in output.

### 2.3 Other points #290 leaves to the owner (outside section 7, quoted)

- §2 (CLI output): "Ask the owner whether paths stay absolute and what a parse error should say (#170 wants "not supported", not 20 to 60 expected tokens; 12 spec `errors` lines match Ohm's `Expected` text)." Keep `file:line:col: message` and the JSON fields `file`, `line`, `col`, `message`, `notes`.
- §3 (oracle): "**Do not copy known bugs.** The reference says "(a known bug)" 52 times, for TS behaviour it does not endorse. Ask the owner what is intended and write it as a spec block."
- §3: "**Use the open bugs as regression tests.** … Each has a repro: make it a test of the intended behaviour once the owner agrees, else a divergence listed by issue number." Its themes: follow-on and misleading diagnostics (#112, #278, #286); constant arithmetic and floats (#115, #280, #283); unsound ranges and bounds proofs (#89, #114, #144); accepted programs that do not assemble (#45, #96); test-build scoping (#74, #122, #267); layout and framings (#80, #287); `fmt` and the editor (#150, #284); the loader (#279).
- §3.6: the monkey-fist port's levels. "a Rust-built `core.wasm` must make the TS-built one's levels."
- §4.5: "How a constant expression is checked against a type is not settled: today it is the operand furthest from zero (#115, #137, question #193)."
- §4.12: "The parser refuses nesting past 128 (`MAX_NESTING` in `parser.ts`). D41 (#271): WAT nested deeper than wabt reads is one error … (weights and the limit 7000 …). Binary encoding has no such limit; whether 128 and 7000 stay is the owner's call."
- §4.13: "Emit none [custom sections] by default (golden parity). A name section (#170: traps say `wasm-function[416]`), for example behind a flag, is the owner's call."
- §4.10: one file reached by two paths is two modules today (#279): "key modules by real path, with a fallback where there is no file system."
- §8.1: "Ask the owner where the Rust code lives: this repository (for example `crates/` beside the bun workspace) or a new one." §8.2: "One branch and PR per milestone. Never merge: the owner merges, with merge commits only."
- §10.4: "Keep a divergence list keyed by issue number, each entry agreed with the owner."
- Preamble: "Start only once the owner calls the design stable." "reach parity; do not redesign the language."

### 2.4 Crates and tools #290 names, with any version pinned

| Purpose | Named in #290 (body or addendum) | Version pinned |
|---|---|---|
| TS toolchain (today) | Bun; `gh` | Bun **1.4.4** ("was used here") |
| TS parser (to replace) | ohm-js | **17.3.0** |
| Assembly and validation (today) | wabt (npm, as wasm); golden hashes depend on its encoding | **1.0.39** |
| Optimizer (`-O`, `--release`, size budgets) | binaryen, via the **`wasm-opt`** crate, which bundles it ("check its version against 129.0.0, and mirror `settings()` and `features()` in `wasm.ts`") | binaryen **129.0.0** (size budgets use it, with a 2% margin) |
| Syntax tree | **rowan** "or similar" (lossless, error-tolerant recursive descent) | none |
| Incremental checking | **salsa**, in rust-analyzer's style ("query-based and incremental") | none |
| Emit / validate / print | **`wasm-encoder`**, **`wasmparser`**, **`wasmprinter`** (or **`wat`** to read text) | none |
| Running `test` / `run` | **wasmtime** (compiled) or **wasmi** (interpreter); "check wasmi's SIMD support before using it in the browser" | none |
| Language server | **`lsp-server`** or **`tower-lsp`** | none |
| Browser build | **`wasm-bindgen`**, target `wasm32-unknown-unknown` (no `std::fs`, threads, processes or clock in the core) | none |
| Native `lib` backend (addendum) | **cranelift** with **`cranelift-object`** (x86-64 and arm64, iOS and Android arm64 included; no 32-bit ARM) | none |
| Native fallback (addendum) | wabt's **`wasm2c`** (today's `encantis lib`, #291), "or a small C emitter" for 32-bit Android | none |
| Bindings (addendum) | **WIT**, with generated bindings for Dart, Swift and Kotlin | none |
| Today's run hosts | `node:wasi` (`run`); Bun's WebAssembly engine (`test`) | none |

Wasm target: **Wasm 2.0** (SIMD, bulk memory, multi-value, reference types). #292 asks whether to add a Wasm 1.0 (MVP) option. Spec sizes quoted in #290: 820 spec tests on main 1382bb3; 113 golden wasm hashes; 14 size budgets.

### 2.5 Addendum comment (owner, 2 December 2026), key points

- Posted after #291 (`encantis lib`). "Rust's wasm ecosystem is the strongest of any language … use it rather than port what the TypeScript compiler does around wabt and binaryen."
- **Output:** write binary directly with `wasm-encoder`, validate with `wasmparser`, keep a WAT printer (`wasmprinter`/`wat`) for `compile` and the reference's `wat` blocks. This removes wabt's parser and the D41 nesting limit (#271). "Keep codegen iterative, not recursive, so that deep code cannot overflow the compiler's own stack."
- **Optimizing:** the `wasm-opt` crate keeps binaryen; `release()`'s tries (#259) carry over.
- **Running:** embed `wasmtime` or `wasmi`, so no Node or Bun is needed; the 12.6 test host becomes Rust code.
- **Native libraries:** make `lib` a compiler backend through Cranelift (`.o` or a static library with a C ABI, no `wasm2c`, no C compiler). The #291 memory modes become codegen choices: `guard` (reserve address space, let a fault trap), `bounds` (explicit check per access), `none` (rely on compile-time checks). Measured through wasm2c on the monkey-fist generator: guard or no checks 9.8 to 10.3 s, bounds about 16 s, wasm in Node about 14 s. Cranelift has no 32-bit ARM: keep `wasm2c` or a small C emitter for that.
- **Bindings:** consider WIT for exports and generated Dart, Swift and Kotlin bindings. Today the host copies data in and out by hand, since Encantis pointers are offsets into wasm memory.
- **Editor/browser:** `lsp-server` or `tower-lsp` with `salsa`, and the same core built to `wasm32` with `wasm-bindgen`; keep file access and threads out of the core.

## 3. Open issues by label (pull requests excluded)

Fetched 3 December 2026 with `issues?state=open&labels=…&per_page=100`, paged until empty, with items that have a `pull_request` key removed (none had one).

### 3.1 `question for humans`: 69 open

#290 says "68"; the count now includes #292 (opened later) and #173 (the handoff itself).

- #167 Question: run-time function values (indirect calls): adopt the design in #166, and with which of its 14 decisions? _(also: enhancement)_
- #169 Question: enums (tagged unions) and Option(T): which layouts, and what to build first _(also: enhancement)_
- #170 Tracking: what a 37.6k-token board-builder port needed from Encantis _(also: enhancement)_
- #171 Question: pursue the simplification proposals of a design review?
- #172 Idiomatic loops cost release bytes over hand-written ones: find where the bytes go and what the lowering can fix _(also: enhancement)_
- #173 Handoff: where the reference, examples and design work stands (20 November 2026)
- #174 Extension: move Marketplace publishing to Trusted Publishing before global PATs stop working (January 27, 2027) _(also: extension)_
- #177 Extension: publish to Open VSX as well? _(also: enhancement, extension)_
- #178 Extension: check 0.3.1 by hand in desktop VS Code _(also: extension)_
- #184 Extension: Find All References and Rename across the files of a program _(also: enhancement, extension)_
- #187 Extension: WAT preview, jump between source and WAT, and optimize on the web? _(also: enhancement, extension)_
- #190 Question: what should `mut` mean before a literal that is not laid out, such as `mut 5`?
- #191 Question: should `int(N)` and `float(X)` be refused when written as types in source?
- #192 Question: should a constructor call `Point(1, 2)` go wherever a tuple literal can?
- #193 Question: which number of a constant expression is checked against its type?
- #194 Question: should a typed constant (`7:u32`, a typed `def`, `sizeof(T)`) give `x & K` a range?
- #195 Question: should a comparison narrow a variable up to its first later assignment?
- #196 Question: should `if c {...} else { return }` and a numeric `match` arm narrow a variable?
- #197 Question: should a negative constant be accepted as a pointer address (`let p: *u8 = -1`)?
- #198 Question: should an `enum` declaration be refused until enums are implemented?
- #199 Question: should `p as *T` be refused for an optional pointer `p: ?*T`, as for `?[]T`?
- #200 Question: should casts between a pointer and a float (`p as f32`, `x as *u8`) be refused?
- #201 Question: should a const pointer convert the mutability inside its target, as a const slice does?
- #202 Question: should `[!]T` without `*` be refused, keeping only `*[!]T`?
- #203 Question: should `.len` and `.wid` of a fixed-length type be `u32` constants, as `sizeof(T)` is?
- #204 Question: should a type written on `data` always be the type of the name?
- #205 Question: should unnamed multiple results take a value with named fields by position?
- #206 Question: should a parameter be refused a module-level name, as a `let` is?
- #207 Question: should the last expression of a block body be the result when the result is unnamed?
- #208 Question: should a function that builds its result in a loop name the result?
- #209 Question: with named results and `defer`, what does each kind of exit return?
- #210 Question: should `return value` fill named results by position, as a trailing value does?
- #211 Question: should a named-result body ending in an `if` with one valueless branch be refused?
- #212 Question: should a match that no arm matches be refused at compile time, do nothing, or trap?
- #213 Question: should a match pattern that an earlier pattern already matches get a warning?
- #214 Question: should a match pattern outside a ranged subject's range be refused?
- #215 Question: should `for row in p` walk the rows of a packed `*[NxM]T`?
- #216 Question: should a source import's written signature be checked against the export?
- #217 Question: should a cast of a constant (`4 as u32`) work as a length, bound or comptime argument?
- #218 Question: should `sizeof data` be accepted in a global's initializer and in `data` values?
- #219 Question: should `memzero` accept a pointer to one value (`*mut T`)?
- #220 Question: should a test without a name, or statements beside nested tests, be refused or run?
- #221 Question: which file is the source of truth for syntax, grammar.md or encantis-grammar.ohm?
- #222 Question: should a `*mut` argument be exact for a const parameter when no function takes `*mut`?
- #223 Question: should a destructuring pattern need a part for every field, with `_` to skip one?
- #224 Question: should `_` be accepted as a discard binding in loops and `let`/`set` patterns?
- #225 Question: should `&` before a value that is already a pointer, slice or string be refused?
- #226 Question: should an integer division by the constant 0 be a compile-time error?
- #227 Question: in `1 << n`, should the constant take the type where the shift is used, not the count's?
- #228 Question: should `??` and `if let` accept a range proven at compile time, as for an index?
- #229 Question: should a constant row index into a packed array field give the row's `*[M]T`?
- #230 Question: should the index of an element loop over a `*[N]T` be a `u32#N`?
- #231 Question: should `for i in n` with a ranged count `n` give `i` a range?
- #232 Question: should assigning a loop's own variables be refused as read-only?
- #233 Question: which crypto examples are for a host, and so export their memory?
- #234 Question: should the Ed25519 example take messages of any length, not trap above 4096 bytes?
- #235 Question: should Ed25519's point decoding refuse non-canonical encodings, as RFC 8032 does?
- #236 Question: should Lantern dash at full speed when the stick is only part way tilted?
- #237 Question: should a `memcpy` length whose range fits the buffer count as verified?
- #238 Question: `x: u32`, as the sources write it, or `x:u32`, as fmt prints it?
- #239 Question: where should `examples/math/trig/test.ents` (strings handed to a host) live?
- #240 Question: should Lantern keep requiring `init()` before its first `frame()`?
- #241 Question: what should crit-bit's `first()` do on an empty tree, where `""` is a valid key?
- #242 Question: how much should the allocator examples check the offsets a caller passes?
- #243 Question: what cost should `sort_ids` give an id past its cost table?
- #244 Question: should `write-float` keep trapping on NaN, infinities and values from 2^64?
- #245 Question: should `types/pointer-globals.ents` keep its 10-byte assert that both arrays fit?
- #246 Question: rewrite, remove or fold in the stale `docs/memory.md` and `docs/constant-time.md`?
- #292 Option to emit WebAssembly 1.0 (MVP) for older engines and wasm2js _(also: enhancement)_

### 3.2 `bug`: 135 open

- #41 CLI `<file>:<line>:<name>` queries match the name as a substring, including inside comments
- #42 fmt prints `[]?[]T` as `[] ? []T`
- #44 `fmt f.ents -o out` formats f.ents in place, then fails on `-o` as a file
- #45 Identifiers with non-ASCII letters pass check but produce WAT that does not assemble
- #46 A number or hex/base64 string literal directly followed by letters or digits is split into two tokens
- #47 A closing brace cannot be written in a template literal's text
- #48 `export "name" func(...)` of an anonymous function checks OK but exports an undefined `$anonymous`
- #49 Exporting an anonymous function or a destructured global without a name is reported as an internal parser error
- #50 The statements of an anonymous `test`, or of a test that also has nested tests, are silently never run
- #53 `memory` declaration sizes are not checked: negative, dozenal, min above max, over 65536 pages, or smaller than the data
- #54 The type `^T` parses but has no semantic action: internal parser error
- #55 `[N]mut T` is accepted and the `mut` is silently dropped
- #56 Saturating operators `+|`, `-|`, `*|` compile as wrapping `+`, `-`, `*`
- #57 Inferred length `[_]` in a declared type: a compile crash for `*[_]T`, refused for `[_]T`
- #58 `fmt` removes the indentation of an arrow body continued on the next line
- #59 Passing or storing a function value checks OK and emits invalid wasm
- #60 `mut` on a number or tuple literal is not put in memory: the number is used as an address, or the `mut` is dropped
- #62 `encantis test` prints FAIL with no reason when a test traps
- #63 A `def` whose value is a cast is refused as not a compile-time constant
- #64 `encantis check` (and compile, wasm, test) never prints warnings
- #65 Pointer arithmetic is unrestricted: any operator, any pointer kind, and `p - q` is a pointer
- #66 An exported function trusts its ranged and narrow parameters: a host value out of range defeats compile-time bounds proofs
- #67 A load through a pointer cast from an integer emits no memory: invalid wasm
- #68 `&` of an element of a slice that is not a variable passes check and crashes codegen
- #69 No bulk copy into a slice of run-time length: the range copy says "use memcpy", and memcpy refuses slices
- #70 An untyped integer constant between 2^63 and 2^64 - 1 defaults to i64 and silently becomes negative
- #71 `data c: [3]i32 = [...]` (a value-array annotation) checks OK and emits invalid wasm on use
- #72 A `def` of a tuple is refused with a message about array/string literals, plus a second misleading error
- #74 A function or import declared in a test block is visible to every later test, and replaces the module's function there
- #76 A comment inside a hex string `x"..."` is accepted and its characters are decoded as hex digits: wrong bytes
- #77 A base64 string of base64 characters but an invalid length or padding is an internal parser error with no position
- #78 Returning a call of a function with no result, from a function with no result, is refused as `cannot assign () to ()`
- #79 A typed `def` whose value does not fit its type is accepted at the declaration; the error appears at each use, and never if the def is unused
- #80 `data` annotated with a pointer to a struct or a number lays out no literal: a null pointer, or the number stored as an address
- #81 `.len` of an array literal is refused, while `.len` of a variable holding the same array works
- #82 Framings combined with a dimension (`*[2x!]u8`, `*[!x!]u8`) pass check but are laid out and read wrong; `.len` of a `*[!x!]u8` crashes codegen
- #83 `.*` on a many-pointer or a `*[!]T` checks as the pointer itself, then loads 4 bytes and uses them as an address
- #84 A packed array written without `*` (`[2x3]u8`) indexes its rows one element apart; a `*[2x3]u8` does not convert to it
- #85 A name for a ranged integer type proves nothing as an index
- #86 `.ptr` of a `*mut [N]T` is a read-only `[*]T`
- #87 `?` cannot be written before an applied generic type: `?Box(u32)` is a syntax error
- #88 A failed member or tuple index reports a second, spurious type error
- #89 A plain or wider-ranged unsigned value is accepted for a narrower ranged type: a `u8`, `u16` or `u8#200` passes for a `u32#4` and defeats bounds proofs
- #90 A mutable slice, or a `*mut [N]T` used as a mutable slice or many-pointer, converts to one of another element type: writes through it break a range or a const promise
- #91 A float constant beyond its type's finite range checks OK and emits WAT that does not assemble
- #92 A function named like a primitive type is declared without error but never called: `u32(x)` is always the cast
- #93 Two `type` declarations of one name are accepted; the last one silently wins
- #94 Calling a name for a primitive type, `Count(x)`, gives a misleading pair of errors
- #95 A function with a capitalised name is parsed as an anonymous function, and its parameters are reported as unknown identifiers
- #96 Two parameters, or two named results, with the same name pass check: the parameters give WAT that does not assemble, the results share one variable
- #97 A `def` whose value is in parentheses, `def k = (1 + 2)`, is refused as an array/string literal
- #98 Results that are partly named: a block body that ends without `return` gives wasm that does not validate
- #99 A statement after the last `return` of a body is reported as `function 'f' can reach its end without returning a value`
- #100 A type view on a slice, an array held in registers, or a number passes check and compiles wrongly
- #101 `set` with a literal that does not fit reports follow-on errors for variables that are fine
- #102 `set (a, b, c) = f()` with a call that returns two values is accepted, and `c` is silently left unchanged
- #103 A tuple or struct literal cell rewrites its constant fields every time it is evaluated; an array literal cell does not
- #104 `break` or `continue` outside a loop passes check and gives a module that does not assemble
- #105 `for i, j in n` over a count is accepted and never sets `i`
- #106 A parameter without a name is left out of the wasm function: calls to it do not assemble
- #108 The part names of an exported multi-value global are not checked against other export names: check passes and the module fails to validate
- #109 `encantis run` silently does nothing for a module without `_start`, and prints a Bun stack trace for one that does not export `memory`
- #110 The did-you-mean of an unknown type suggests any name, such as a function or a parameter, which cannot be a type
- #111 `sizeof data` is 0 in a program with no data, so free memory starts at the none address 0
- #112 A builtin call with the wrong operands, or a call of an unknown name, reports a second, misleading error
- #113 A struct field written `[!]T` (without `*`) has no size: a field after it reads the struct's address, and `data` of the struct crashes the compiler
- #114 A plain `u8` is refused for `u8#256`, the type that holds every `u8` (also `u16` for `u16#65536`, `u32` for `u32#4294967296`)
- #115 A constant operator expression is reported by its operand furthest from zero, not its value; a computed 0 is none for an optional slice only when every operand is 0
- #116 `x + K` on a ranged `u8` or `u16` gives a range past the type's width (`u8#200 + 100` is a `u8#300`), refusing an index that wrapping keeps in bounds
- #117 A refused range of a `*[!]T` or a `*[NxM]T` reports a second, spurious `??` error
- #118 Whether a constant expression fits an unsigned type depends on its operands' size: `2 - 3` is accepted as a `u32`, but `0 - 1` and `(0 - 1) + 1` are refused
- #119 `set` with a tuple literal longer than its pattern is refused, though a shorter pattern sets the first fields
- #120 A comparison with the constant on the left of `==` or `!=` does not narrow (`3 == i`), while `i == 3` and `4 > i` do
- #121 A nested `if` of array literals in an untyped `let` reports three follow-on errors at literals that are fine, and suggests a cast that cannot be written
- #122 In the test build, a module function takes the parameters of a test function with its name: the compiler crashes, the build does not assemble, or a test function answers a generic's requirement
- #123 Method-call form refuses a builtin when a variable has its name, and says no function accepts a value that a hidden function does
- #124 `p.* = v` on a `*mut [!]T` passes check and stores the address of `v` over the array's first bytes
- #125 With named results, a last bare `return` changes what a deferred assignment to a result gives the caller
- #126 A refused `let` pattern declares none of its names: each later use adds `unknown identifier` with a misleading did-you-mean
- #127 A `data` block or function declared in a test is used above its declaration in the test build, where the checker took the name for the module's: silent wrong values
- #128 `return` with a value is accepted in a test block, and the value is evaluated and dropped
- #129 A generic type applied with too few arguments reports a spurious argument-kind error, listed before the count error
- #130 A constructor call as the whole value of a `data` is refused, and the name is then undeclared, so every use reports misleading errors
- #131 A tuple literal with an element that is a type name is typed with `i32` for that element: a second error that prints a type nobody wrote
- #132 Two parts of a binding pattern that take one field: all but the last are silently never set (`let (y:, b) = p` leaves y at 0)
- #133 An untyped constant expression whose value fits no i64 (`10000000000 * 10000000000`, `1 << 64`) is accepted as an i64 in a `let` or `global` and wraps silently
- #134 A literal argument for functions that share a name, one with a ranged parameter: the call silently goes to the unranged function instead of being ambiguous
- #135 `sizeof` of a function type is refused as a "dynamically sized type"
- #136 A struct of more than 4294967295 bytes is accepted behind a pointer: `sizeof` of it gives WAT that does not assemble
- #137 A count loop over a constant expression takes its variable's range, and whether the count is negative, from the operand furthest from zero: `for i in 2 - 3` runs ~4 billion passes with `i` typed `u32#3`, reading past an array unchecked
- #139 No 'never used' warning for an unused function that shares its name with one an imported generic's instance calls
- #141 The did-you-mean of an unknown identifier suggests a type name, which cannot stand as a value
- #142 The value of an arrow body in a `for` loop, or of an arrow branch of an `if` used as a statement, is not dropped: the module does not validate
- #143 Bounds-check messages print a `*mut [N]T` as `*[N]T`
- #144 A string laid out for a pointer to ranged bytes is not checked against the range: an index it proves reads past an array
- #145 `&` before a string where a pointer is wanted is refused with `cannot assign *[3]u8 to [3]u8`, though `let p = &"abc"` is the string's `*[3]u8`
- #146 `[]` given for a `[0]T` value: invalid wasm as an argument or a result, a compiler crash as a global's value
- #147 lib/stack.ents `alloc` aligns its offset into the stack, not the address: a `*[!]T` data block makes every allocation misaligned
- #148 An `if` as the arrow body of a function with no result is refused as `cannot assign () to ()`
- #150 fmt drops the space between a closing `]` and `as`
- #151 fmt puts a space after a prefix `!`, `-` or `~` that follows `assert`: `assert ! ok(0)`
- #152 test-vectors/ed25519.json's `rfc8032-1024` vector is not RFC 8032's TEST 1024: its message is 163 bytes, not 1023
- #154 fmt removes the extra indentation of a line that continues a statement on the next line: `+ 3` under `let b = a` is put at the statement's indentation
- #155 Source nested 256 deep, within the limit, is refused as `nested too deeply to parse` when part of the JS stack is in use; parser.test.ts's 256-level test is flaky
- #156 fmt prints `sizeof(T)` as `sizeof (T)`
- #157 An array literal or template of `[!]u8` elements (written without `*`) stores none of its run-time elements
- #158 A field read or written through a pointer computes its address with `i32.add`, not the `offset=` immediate reference 11.4 describes; release builds keep the add
- #159 fmt removes the space between `assert` or `defer` and a following `(` or `[`: `assert (x + 1) == 3` becomes `assert(x + 1) == 3`
- #160 examples/examples.test.ts runs each test of an example on a fresh instance, while `encantis test` and reference 12.3 run a file's tests on one instance
- #162 Reference 11.5 lists `&`, `|`, `^`, `~`, `==` and `!=` on a wide integer as `$__w` helper calls; the compiler writes them inline, one `i64` instruction per limb, unless an operand is a call or another computed value
- #163 A right shift of two constants takes its count modulo the width: `60 >> 34` is 15 as a u32 and 0 as a u64, though reference 4.2 says two constants shift exactly
- #164 A `def` used above its declaration is compiled as a constant of its default type and converted (`i32.wrap_i64 (i64.const …)`, `f32.demote_f64 (f64.const …)`): as an `f32` it can round to a different value
- #249 examples/data/trie/trie.ents: walk-trie never returns on a trie with a cycle _(also: examples)_
- #250 examples/math/trig/strcmp.ents: a string of 2^31 bytes or more compares as before the shorter string it starts with _(also: examples)_
- #260 A `data` name in a global's initializer is read as its value type: `global gb: [*]u8 = buf` is `cannot assign [8]u8 to [*]u8`
- #261 A function imported in a test takes its signature from the module's function of that name: check passes and the test build does not validate
- #262 lib/vec computes its size in a u32 that wraps before alloc sees it: `vec(u64, 0x20000000)` gets no storage and its first push overwrites the next allocation
- #267 A function declared in a test sees the test's `let`s while it is checked, so its own `let` or loop variable cannot take a test variable's name
- #269 A test build of two files whose tests share a name exports that name twice (`programToWatWithTests` with several `testFiles`)
- #272 A self-referential type written out one level (`(next: ?*Node, v: u32)` for `Node`) makes a second generic instance and is refused for a comptime function parameter
- #274 A non-integer index (`xs[true]`, `xs[p]` with a struct, `w[true] = 1`) reports a second error calling it an unproven or run-time index
- #275 A function a nested test declares is refused at its uses when its group has a data block or def of that name
- #276 A source file that only an imported module's tests import becomes part of the importer's test build
- #277 A chain of about 150 `elif` branches is too deep for wabt, so the CLI cannot assemble it
- #278 Messages print an unknown type inside a pointer or slice as `i32` (`*[4]i32` for `*[4]Nope`)
- #279 One source file imported through two paths (a symlink) is loaded as two modules: its globals exist twice
- #280 An `f32` worked out from an expression is computed in `f64` in a repeat literal, a table row or a packed array of data
- #281 A comptime value argument or an array length naming an unknown type-like name, or calling a builtin wrongly, gets a misleading message
- #282 Renaming a field does not edit the body of a generic function that has no instance
- #283 `-k` for an untyped `def k = 0` is +0 as a float, while `-(0)` written out is -0
- #284 Rename and references at a test's refused function go to the module's functions
- #285 Data whose one number is negated in parentheses (`data h: f64 = -(1.5)`) is refused, and its name is then undeclared
- #286 Messages that write a type as written leave out an array's framing: `*[!]u8` is printed as `*[]u8`
- #287 A tuple given as an element of number array data is accepted and laid out as 0
- #289 A pointer bound by a match pattern is the module's only memory use: no memory is declared, and the wasm does not validate

## 4. Issue #173: "Handoff: where the reference, examples and design work stands (20 November 2026)" (summary)

Opened by the owner on 20 November; the body was last updated 2 December. It has no comments.

1. It maps the open work left by the agent sessions that wrote the reference (#149), rewrote the examples (#165), and worked through the decisions on #168, #169 and #172.
2. Merged: #149 and #165 (reference and examples, 20 November); #263 (compiler fixes); #259 (#172's loop lowerings); #271 (enums, §2.9, #169 stage 1, decisions D1 to D41); #268 (non-escaping nested functions, 13 decisions, rules N1 to N42); #291 (`encantis lib` through `wasm2c`).
3. Open PRs: #288 (`CLAUDE.md` working conventions: complete reference on every branch, little magic and zero cost, breaking changes fine before 1.0); #166 (draft research archive, including `review-tools/`); #295 (FFI layer for `lib`); #296 (tooling fixes, includes #153).
4. #294, a function-for-function Rust port: about 20 times faster and matching the TS on the spec, the golden hashes and about 500k LSP messages. It is a record only, since the owner judged it "the wrong codebase to keep".
5. Handoffs: #290 (Rust rewrite brief and its addendum on wasm tooling), **#293 (fresh first-principles Rust design, the follow-up to #290)**, and creationix/monkey-fist#3 (the game switches to the Encantis generator).
6. Decided (23 to 24 November): closures are non-escaping nested functions; enums follow §2.9; `let` stays function-scoped; adopt the L lowerings and the rse release try; no work on TS checker speed; a Rust rewrite once the design is stable.
7. Decided (27 November and 2 December): concise PR descriptions; the game may be named in this repo; levels may change, but the web and Flutter versions must make identical ones; the web game will drop its JS fallback.
8. Waiting: 68 (now 69) `question for humans` issues, #190 to #232 from the reference and #233 to #246 from the examples.
9. Waiting: the unlabelled decisions in merged PRs, #268's 13 and #271's D1 to D41. D41 matters most: code nested past wabt's depth is refused, which rejects some programs, such as about 70 nested `while`s, that main used to assemble.
10. Waiting: #167 (run-time function values, with the design in #166) and #169 stage 2 (`Option(T)`, `let ... else`, nested patterns, qualified variants).
11. Waiting: #170 (memory that survives scopes, type imports, re-export), #292 (Wasm 1.0 output), #171 (simplification proposals), and #172's remainder (P rules, a reverse loop form, documenting `loop { … break when }`).
12. Breaking changes since v0.4.0, to be checked before release: #263 (new refusals; a signed count loop compares `i` as unsigned), #259 (a wrapping walk traps), #271 (`f32` literals now the nearest `f32`; `data` numbers type-checked; the D41 depth refusal).
13. Bugs: 135 open with repros. Fixed by the merges but not yet closed: #161, #51, #52, #273, #264 to #266, #270, #75, #107 and #140. #122 is only partly fixed.
14. Filed 24 November to 2 December and still open: #267, #269, #272, #274 to #284, #286, #287, #289. `examples`-labelled problems: #247 to #253.
15. In flight: nothing.
