# Where the new compiler parts from the port

Each place where the new compiler (`ents-*`, [ents-README.md](ents-README.md)) does other than the port (`encantis-*`) and the TypeScript implementation, and why: a known bug fixed, a choice the design asks the owner about ([docs/compiler-design.md](../docs/compiler-design.md), section 11), or a difference in what is emitted that the program cannot see. A difference the differential run (`ents-spec --diff`) finds that is not here is a bug of the new compiler.

## Not seen by a program

- **Constants are computed when the program is compiled.** A constant expression that meets a type (`let x: u8 = 3 * 4 + 1`, `1 << 5` in a `u32` operation) is one `i32.const` / `i64.const`; the TypeScript compiler emits each operation. The value is the same, and so is every error: the checker computes the constant exactly first in both. The modules' bytes differ, which is why the golden hashes do not hold the new compiler (design, question 4).
- **Each function type is written once** in the type section.
- **A function whose every path returns** ends in `unreachable` only where the last instruction does not return already.

## Messages

- **Syntax errors** say what the recursive-descent parser expected and found (`Expected "}" to close the block, found the end of the file`), where Ohm lists every token it could have taken. The token expected is quoted as Ohm quotes it (`"=>"`), and the messages the reference words (3.4, "There is no lambda": `there are no lambdas`, `a function is not a value`, `a function is declared with func`, `export is written at module level`, and the body left open, `Expected "}": the body that starts at line L does not end before this declaration`) are those words, at the places the reference gives. An assignment where an expression goes on (`for i in n => t += i`) is reported at its `=`, where Ohm stops. Design, question 2.
- **What the skeleton does not have yet** is `... is not supported by the new compiler yet`, where the port compiles it: types other than numbers and bools, pointers, slices, data, arrays, structs, tuples within tuples, enums, `match`, imports, generics, builtins (`the builtin 'max' is not supported ...`), functions that share a name, functions of a test that use the test's variables, `for`, `defer`, `if let`, `??`, integers wider than 64 bits. Each goes away in the milestone that reaches it (design, section 12).

## The language as decided after the reference

- **Names take no hyphen** (the owner's decision, design 4.4): `n-1` is `n - 1`. Until the reference is rewritten for it, its blocks that name things with hyphens (`max-size`, `prime32-1`, `all-but-low`) fail here, and the port still reads them as names.

## Known bugs fixed

None yet: the skeleton reaches none of the reference's known bugs. Each one fixed is listed here with the owner's answer from [ents-QUESTIONS.md](ents-QUESTIONS.md).
