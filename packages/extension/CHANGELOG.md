# Changelog

## Unreleased

- A loop over a range is the loop over its bounds, so it's no bigger than one written by hand (#584). `for i, u in units[lo..hi] ?? []` is 189 bytes, where it was 241; a loop over `rest` in `if let rest = xs[from..]` 154, from 217; `for c in track[from..end]` of a many-pointer 126, from 136; and `for i, x in xs[1..] ?? xs` 165, from 210. `if let`, `??` and `== none` test only whether a range fits, and the address of an empty range is worked out only where something can see it. A slice that isn't in memory, stated at address 0 or past 4 GiB, has ranges like any other there, where one that started at address 0 was none.
- **Breaking:** a comparison of two variables proves the range between them: after `assert from <= end && end <= row.len`, `row[from..end]` is a `[]T` with no check, up to the first assignment of either, and so is `s[from..end]` of a slice after `assert from <= end && end <= s.len`. It was a `?[]T`, so `let r = row[from..end]` can no longer be assigned a range that may be none, or `none`, later: write the type, `let r: ?[]mut u8 = row[from..end]`, as the error says. The same goes for a part of a tuple, `let t = (row[from..end], 1:u32)` and then `t.0 = …`, and for the result of a generic, `let g = pick(row[from..end])`. Where a bound was assigned after its comparison, the error for the range says which, and on what line (#657).
- The two lengths of a copy are not compared where they are one sum of the same values, however it is written: `t[at..n - 1] = b[at + 1..n]`, `s.pool[s.used..s.used + key.len] = key`, `d[..s.ids.len] = s.ids`, and `d[at..end] = s` after `let end = at + s.len` (#642).
- **Breaking:** a fill or copy no longer tests that the bytes of a slice fit in 32 bits: a slice is a view of memory that is there. Whoever states a length vouches for it: a many-pointer range, a pair `(p, n)`, `s.len = n`, or a slice in memory that a cast or the host made (one the host passes or returns is checked where it comes in, as before). One too large trapped with nothing written. Now a copy, or a fill that is one `memory.fill`, moves its bytes modulo 2^32, and a fill with another value writes elements up to the end of memory, then traps. A count that is no slice's length, `p[..n]` of a many-pointer, is tested as before (#642).
- The `.len` of a fixed array in memory, `b.items.len` or `p.*.len`, is one constant, where it loaded every element and dropped it. A type with a huge array in it, `[4294967295]u8`, no longer runs the compiler out of memory (#681).
- **Breaking:** a constant doesn't wrap, typed or not: where every operand is a constant, each step has to fit its type. `200:u8 + 100` was 44 and is `300 does not fit u8`, and so are `0:u32 - 1`, `-(5:u8)`, `~0:u64 << 8`, which loses bits, `abs(-128:i8)` and `sizeof(u8) - 2`. It is one rule in a body, a `def`, a global, data, a length (`[sizeof(u32) - 9]u8` was 4294967291 long), a range bound, an argument of a generic type and an instance, so in a generic `n - 1` is refused where `n` is 0, also in a branch that isn't taken then. The length of a fixed array is a constant however it's reached: `p.*.len - 2` of a `*[1]u8` is refused as `p.len - 2` is. To fix it, write the number the error gives (in a generic, where each instance has another, it names the instance), or compute in a wider or a signed type: `~0xff:u64` for the mask, `(n as u64) + 1`, `(0x9E3779B1:u64 * 31) to u32` for a hash that is meant to wrap, `300 as u8`. Arithmetic with a variable wraps as before (#692). A length that divides by zero says so, also the count of a repeat.
- **Breaking:** a constant shift count, typed or not, must be at least 0 and below the width of the value, as a literal one had to be. `x >> (32:u32)`, `1:u32 << -1:i32`, `x <<< (33:u32)` and `x <<= k` with `def k = 33:u32` took the low bits of the count, so they shifted by 0, 31, 1 and 1: write that count. In a generic, `1:u32 << n` is refused in an instance where `n` is 32, and `1:u32 << (n + 32)` where it's declared. A count known only when the program runs is still taken by its low bits, and a shift of two literals is exact, so `1 >> 32` is 0 (#692).
- `&`, `|` and `^` of constant bools are constants, as the reference said: `def both = first & second`.
- An error in the type of a comptime parameter that another one decides, `comptime m: u32#(n - 1)` with an `n` of 0, says what it was given and where (`in f(n = 0)`), where it named neither.
- **Breaking:** a value parameter of a generic type has its type in the type's body, as a function's has: with `comptime n: u8`, `[~n]u8` is 255 less `n` long, where it was negative (#682).
- `encantis wasm --source-map` writes a source map next to the module, so that Chrome DevTools shows, steps through and breaks in the `.ents` source, and a trap's stack trace names its line. The code is the same with it and without it, also with `-O` and `--release`; the module gets its functions' names and the map's address after its code (#676).
- **Breaking:** `encantis` refuses a flag it doesn't have, and suggests the nearest: `--source-maps` is `there is no flag --source-maps: did you mean --source-map?`. Such a flag was ignored, and the build was not the one asked for (#676).
- A file `encantis` can't write is one line that says why, where it was a stack trace (#676).
- `lib/stack.ents` has checks for tests: after `let start = checks_on()`, memory that `reset` frees and memory never written read as junk (a length, an index or an address far out of range, a NaN), so a test that uses memory after its scope, or takes `alloc`'s bytes for zeros, fails. `defer all_freed(start)` fails the test where a scope was left open. A release build is the same without them (#685).
- **Breaking:** `reset` of `lib/stack.ents` traps for a mark above the top, as an inner scope's is once an outer one is reset. It took any address in the stack, and moved the top back up over freed memory (#685).
- A comparison with a value that has a range narrows a variable, as one with a constant does: with `n: u32#11` a global, a field in memory, a parameter or a call's result, `i` is a `u32#10` after `assert i < n`, whatever is assigned to `n` later. The other side is bounded too where it is a variable (#641).
- The right side of `&&` is narrowed by its left side, and that of `||` by its left side being false: `i < 10 && xs[i] == 1` needs no check, and `count <= 10 && i < count` makes `i` a `u32#10` (#641).
- The sum or the product of two ranged values has a range where it can't wrap: `row * 8 + k` with `row: u32#5` and `k: u32#6` is a `u32#38` (#641).
- An index or a value refused after a comparison of a field in memory or a global says that these aren't narrowed, and to copy it to a local first (#641).
- Each part of a struct, tuple or fixed array in a variable is a variable to ranges: `assert c.at < 12` narrows `c.at`, and after `let t = (x & 7, n)` `t.0` is a `u32#8` up to its first assignment and takes any `u32`, where `t.0 = n` was refused. A written or named type keeps its ranges. **Breaking:** once such a part is assigned it is a plain `u32`, as a variable is, also where what is assigned is in the range. That reaches an element of an array (`v[0] = y & 7`, then `xs[v[0]]`), a ring's index in a struct (`c.head = (c.head + 1) & 7`), a nested function that reads a part assigned anywhere, and a store through a pointer to the ranged type (`rc.* = t` with `rc: *mut (u32#8, u32)`). Write the type (`let t: (u32#8, u32) = …`) to keep the range; the error says so. A tuple or array value whose parts are ranged is given where the plain ones are wanted, and so is a const pointer to one (`*[2]u32#8` for a `*[2]u32`) (#641).
- `if let`, `elif let`, `??` and `== none` take any pointer or slice, optional or not, and test only one that can be none: knowing more of an index, so that `&xs[i]` is a `*T` and not a `?*T`, never makes a program wrong. An index that is proven isn't tested either: `xs[i % 10] ?? 0` is `xs[i % 10]` (#641).
- A compound assignment reads its left side with the range it has there: with `i: u32#10` and `j: u32#2`, `i += j` is accepted after `assert i < 5`, as `i = i + j` was (#641).
- **Breaking:** a type argument inferred from a tuple or array is without the ranges of its parts, as one inferred from a number was: `id((x & 7, n)).0` is a `u32`. Write the type argument, or index with `& 7` after the call (#641).
- Values that join keep the larger of their bounds: the elements of an array literal, the branches of an `if`, a value and the fallback of its `??`, and the operands of `max`, with a constant's bound its value plus one and a `u8`'s 256. With `x: u32`, `let v: u8 = if c { x & 15 } else { 255 }`, `let v: u8 = max(x & 15, 200)` and `table[if c { x & 3 } else { 7 }]` compile, and so does `bytes[i] ?? 255` for a `bytes: []u32#16` (#649).
- Fixed: an array literal whose elements agree on a wider type than its destination's, `[w, j]` for a `[2]u32` with `w: u64#9` and `j: u32`, compiled to invalid wasm, also in rows, repeats, tuples, pointers, slices, `if` branches and `??` (#649).
- A generic with a comptime value parameter, or that uses `sizeof(T)`, says at its declaration everything that is wrong for every number, whether or not anything calls it: `v.* = true` on a `*mut u32#n`, a `*[4]bool` returned as a `*[4]u32`, a runtime index no length proves. Before, most type errors in such a generic were reported only from a call, and a library function nothing called built with no error (#646, #431). A number of such an error that the source doesn't write is shown as `_`, `cannot assign u32#_ to T (_ depends on n)`. What some number makes right is still left to the instances, now also a range from a value parameter, `s[n..]`, which was refused at the declaration though it is right for 0 (#640). One error no number decides is still said only from a call: a `[n]u8` given for a `[n + 1]u8`.
- A generic is also refused at its declaration where a value fits a length or a bound for no number its parameters can be: a `u32` stored in a `u32#(n + 1)`, and `p[255]` of a `*[n]u8` with `comptime n: u8` (#672), and where a step of its arithmetic fits its type for none, `(n + 5000000) * 1000` (#692).
- The type of a comptime value parameter may name the others, `comptime n: u32, comptime m: u32#(n + 1)`, also in a generic type. `f(300, 200)` was refused at the call: `cannot assign int(200) to u32#9`. One that needs its own number is refused where it is declared (#672).
- Fixed: `check` missed a literal larger than a module can hold, `&[1:u8; 2000000000]`, in a function below a generic that has a literal. Only the build refused it.
- Fixed: a mistake in a generic's body hid the errors its instances' arguments make in other statements (#428).
- Fixed: an error in a generic type applied in a `type` declaration or a signature says which application it is in and where that is required from, `..., in Wrap(u64)`, and is said for each one that is wrong (#386).
- Fixed: a generic that passed its type parameter on to an imported generic with `sizeof(T)` in its signature, to an imported generic type with one in its body, or a function parameter to an imported generic type (`Set(K, hash, eq)`), was refused with an error in the other module's file. A generic and its callers now say and compile to the same in several modules as in one (#671).
- Memory of a type parameter's values can be viewed, `p.u8` and `view(u8, p)` with `p: *[4]T`, where `T` has a class, and `view(T, p)` with `T: int` or `T: float`. An index of the view is checked in each instance, where the size of `T` is known (#673).
- The error of a generic that never stops instantiating itself shows how the chain began: `count(n = 0) → count(n = 1) → count(n = 2) → …`. One that counts down past 0 is refused there: `-1 does not fit u32: ..., in pow(e = 0)` (#638, #692).
- Fixed: a count loop over a global of an imported module, `for i in count`, read the global into a local first, which one over the entry module's own doesn't.
- Fixed: with a global of another module imported under two names, `for _ in n { m = 1 }` ran until the new count where the two are one global, as the loop looked for writes to `n` by name.
- Fixed: a name that nothing declares in a generic type's body went unsaid where the body of the generic that uses the type depends on `T`, as with `sizeof(T)`, and nothing calls the generic.
- An address in data is a constant: a global's initializer, and a value in `data`, can be `&a[1]`, `&p.pos.y`, `a[..4]`, `a.u32`, `view(Pt, a)`, `a.ptr`, `(a as [*]i32) + 32`, `(&a[32]) as [*]mut Land` or `(a as u32) + 128`, where only the data's own address was. Each compiles to plain `const`s. The `.len` of data of a slice type, and of a constant range of data, is a constant as an array's is, in a `def` and a length too (#499).
- A literal whose address a global holds, a string or `&[1:u32, 2]`, is laid out where the global is declared, among the module's `data`, also in an untyped `global name = "abc"` and in `"abc" as u32` (#474). One that is only measured, `"abc".len` in a `def`, a global, data or a length, is laid out nowhere.
- A `def` that names something is worked out where it is declared, and each use is that constant, taken or refused as the value written there would be: after `def n = table.len`, `n` is the length of the module's `table` everywhere, and `def q = a.len / 2` compiles to one `i32.const` where each use divided. Fixed: in `def n = a.len`, a parameter `a` of a function that used `n` took the place of the data `a`, so `n` was another length or a run-time one (#499).
- **Breaking:** data is no value of a `def`: `def d = table` is refused, as `def d = table as u32` was. Use the data's name (#499).
- A length can measure data declared below the type: `type Row = [table.len]u8` above `data table` (#499).
- Fixed: a fixed address given for a slice in `data`, `4096 as *[4]u8` in a `*[1][]u8`, was laid out as the empty slice (#499).
- `a value takes one conversion` writes out the operand as the parser reads it: `[(out: -1:i32 as u32)]` suggests `(-1:i32) as u32`, where it took in the field's name or lost the minus, and a call, a string or a value in parentheses is written out too. Where the operand is long or not certain it gives the rule alone. Nor does a `(` in a string or a pointer type on a line of its own (`global x:` and then `*u32 = v`) mislead the advice on `*p` (#655, part of #560).
- An element in memory and a signed variable that a comparison doesn't narrow say so where they are used, and what to write (#650). The advice says to copy or cast before the comparison, is gone once the place may have been written, and writes out the `let` only where it is sure to fit.
- The reference says that a number is no fallback for an optional pointer: `p ?? 64` is an error, and `p ?? 64 as *u32` the address 64 (#651).
- Fixed: `compile`, `wasm` and `lib`, which leave the tests out, no longer warn that what only tests use is never used (#521).
- A `let` can take the name of a function of the module, which it hides to the end of the block, as a parameter, a loop variable and an `if let` binding could: `let port = port(x)`. **Breaking:** a loop variable or an `if let` binding of a nested function can't take the name of another nested function seen there, as a `let` and a parameter couldn't (#575).
- `if let _ = xs[i]` and `elif let _ = p` test without binding a name, and load nothing. A named part of a pattern takes `_` as well, `let (x:, y: _) = p` (#520).
- **Breaking:** `within` a ranged type, `x within u32#8`, is refused: it saturated to the whole `u32` and only claimed the range, so `arr[f within u32#8]` could read past `arr` with no check. Write `min(x within u32, 7)`, which is a `u32#8` (#599).
- **Breaking:** a `data` with a type declared is of that type, also where its value has one written: `a` in `data a: []u8 = [7]:*[1]u8` is a `[]u8`, and was a `*[1]u8`. A value that does not convert to the declared type is refused: `data a: *[]u8 = [1]:*[1]u8` is `cannot assign *[1]u8 to *[]u8` (#466).
- Fixed: a second memory declaration of 0 pages is refused as a second one only, not also as too small for the program's pointers, whose memory is the first (#513).
- `encantis --help` says where `wasm` and `lib` write without `-o`: next to the source, not to stdout (#455).
- A literal is the same literal directly, at the end of a branch, inside another literal and in a generic's argument. Addressed rows of different lengths agree with typed ones in branches and nested arrays (`if p { [&[1], &[2, 3]] } else { [&[4, 5, 6], &[7:i64]] }` is a `[2][]i64`), and so do pointers of different lengths in the literals of two branches; a set that agreed on `*u8` can still agree on `*i64` with another; and `[P(1, 2), if p { (3, 4) } else { (5, 6) }]` takes `P` in both branches, by name too. Each is laid out once, for the type the whole set has, from its values as written (#554).
- **Breaking:** addressed rows of different lengths have the plain type of their elements, as rows of one length had: `[&[1:u32], &[2:u32, 3]]` is a `[2][]u32`, and was a `[2][]u32#4`. To index with an element and no check, write the range, `let x: [2][]u32#4 = [&[1], &[2, 3]]` (#554).
- A generic's type parameter is inferred from the literals in a tuple argument at the end of a branch, as from one written directly (#555).
- A pattern assigns a tuple from a branch or a part of a literal as it does from a variable: with `v: (u8, u8)` and `u16` variables, `(a, b) = if p { v } else { v }` and `(c, (a, b)) = (5, v)` are accepted (#557).
- **Breaking:** an addressed literal compared with a `[*]T` or a `*[!]T` keeps its own pointer kind, as it does in a `let` with no type: with `p: [*]i64`, `p < &[1, 2]` and `p == &[1, 2]` are refused. To compare with one, give it the type in a `let`, `let q: [*]i64 = &[1, 2]`. A refused comparison with a slice names the type the literal has there, `*[2]i64` and not `*[2]i32` (#556).
- A constant too large for the `i32` it gets says what type to write on it where its place takes one: `let d = if c { 0xffffffff } else { 0 }` names `4294967295:u32` and `4294967295:i64`, and `4294967295 as u64` is `4294967295:u64, with no cast`. One that is computed with, and one at an `i32` that is declared, get no code (#658).
- `x as u8:u32` and `x:u16:u32` say `a value takes one conversion` and write out `(x as u8):u32` and `((x):u16):u32`, as a second `as` does. A literal that its first type doesn't hold, `256:u8:u32`, gets the rule alone (#663).
- The advice on a C dereference writes `p.*` out for a name and its fields, and gives the rule for `*ps` with a `[0]` on the next line and for an element, `*ptrs[i]`. `let &a` says to remove the `&`, and names a keyword (`let &data`). `let mut = 1` and `for mut in xs` say that `mut` is a keyword (#560).
- An integer constant where a float is wanted: a literal is written out (`0` is `write 0.0`, now also at a `T: float`), and an expression says to write its literals as floats, where it named its value: `1.0` for `if hit() { 1 } else { 1 }` would have left out the call. So does `integer and float literals do not mix` (#570).
- A float constant is shown as it is written (`1.0e300`, not `1e+300`) where it is no value of a type parameter, and the hint for a type parameter declared without `comptime` or in lower case has its own name and class, `comptime U: ord` (#570).
- An index or a value refused after an assignment ended the range its `let` started with names the assignment and the range. In a generic, a call of a function that its module declares twice adds no error about its arguments (#574).
- `min(x, 1)` and `max(x, 1)` of an unsigned number are 3 bytes smaller (`max` of a `u64` 2), and `min(x, 0)` of a signed one 2 (#644).
- `if let _ = xs[i]` with a proven index loads nothing either, as the reference says, and `let _ = words[i]` and `words[i]` as a statement don't load an element of `data`. Of a value nothing takes only the calls and what can trap are compiled (#665).
- A constant index is one constant in a debug build's WAT too: `p[3]` of a `[*]u32` is `(i32.load (i32.add (local.get $p) (i32.const 12)))`, with no `i32.mul` of two constants, and `p[0]` adds nothing. A constant address that many loads or stores use is held in a local where that is shorter, so a `[16]u8` at `0x10000` is read and written in fewer bytes (#631).
- A `data` with a pointer to one value written takes any value an element of that type does, and lays it out as that element: `data a: *[]u8 = "ab"`, which passed `check` and crashed `compile`, is a cell that holds the slice, and so are `[1]`, `&[1, 2]`, `"ab"[1..]` and other data, also for a `*?[]u8` and a `**[]u8`, and so is an `&` given for a `*[]u8`. `data w: *u32 = k + 1` and `data spot: *Color = Red` are accepted too (#661).
- Fixed: `check` accepted an array of other values among structs, enums, or pointers to them in `data` (`data a: []Pt = [[1]]`), a tuple for an enum and a string for an element that is a `*[]u8`, and `compile` crashed. Each is refused, with the type it is given for (#661).
- Fixed: `data a: **[2]u8 = "ab"` and `data a: *mut *u32 = mut 5` had the bytes of the value where the pointer to it goes, so `a.*` was a wrong address. They are a cell that holds the address of another (#661).
- Fixed: a global slice of strings or arrays among its elements, `global a: []u8 = &["ab", "cd"]`, had the number of elements written, 2, for its length. It has the number laid out, 4 (#677).
- **Breaking:** an array literal inside an array literal is one element, never spread among the outer one's, in `data`, a global and behind an `&`. It was spread among the elements of a slice or a `[*]T`, and among structs its count was wrong: `data a: *[2]P = [[(1, 2), (3, 4)]]` was refused for having 1 element where `*[1]P` was accepted. Remove the inner brackets. Refused now (#677):
  - among structs or variants: `data a: []P = [[(1, 2), (3, 4)]]`, `[[A, B]]` for a `[]E`;
  - among the numbers of a slice, as it was for a `*[N]u8`: `[[1, 2], [3]]` for a `[]u8`. A string there is still its bytes, `["ab", 3]`;
  - among pointers to one value, an array or a string: `[[(1, 2)]]` for a `[]*P` (write `[&(1, 2)]`), `["ab"]` for a `[]*u8` or a `[]?*u8` (write `[]*[2]u8`, or `[&97]`), as `let p: *u8 = "ab"` was.
- **Breaking:** what an array laid out in memory holds is checked against the elements it fills, at any depth and whatever type is written on it. These compiled, to data of the wrong size or type, and are refused (#677, #661):
  - a string or an array with its type written, in a repeat, for elements of another size: `["ab":*[2]u8; 2]` for a `*[2][2]u32`;
  - an address where the value it points to goes: `[[&5]]` for a `[]*u8`, `[[&[1, 2]]]` for a `*[1]Pt`;
  - `[[[1, 2], [3, 4]]]` for a `[]*[2]u8`, which has an array more than the type;
  - `&[x, 1]` for a `**[2]u8` with `x` known only at run time, as `&[[x, 1]]` was for a `*[1]*[2]u8`.
- **Breaking:** an array with the type of other elements written on it, in a repeat, is refused, though its data was right, as the same value was elsewhere: `[[1, 2]:[]u8; 2]` for a `[][]u32`, as `[[1, 2]:[]u8]` was. Drop the type (#677).
- Fixed: the bytes a placed `data` takes are those it is laid out as. They were counted apart, and a count that was wrong let two overlap: after `data a: []P @ 8 = [[(1, 2), (3, 4)]]`, the next data was put inside `a` (#677).
- Fixed: a named slice as the one value of a `data`, `type S = []u8` and `data a: *S = "ab"`, crashed the editor's hover and hints, though `check` accepted it (#661).
- A refused value says nothing more where it meets others: `[[&(n + 0), &2], [&(3:i64), &4]]` has the one error of its first `&`, and no `cannot assign i64 to i32` (#669).
- **Breaking:** a `global`, a `data` or a literal laid out (`&[…]`) with no type written is of the plain type, with no range, as a `let` and an inferred type argument are: `let p = &[x & 15, 3]` is a `*[2]u32`, and was a `*[2]u32#16`. To keep the range, write the type: `let p: *[2]u32#16 = &[x & 15, 3]`. An index into one that its value's range would have proven says so, with the type to write (#678).
- An index refused for a range that may pass the end says that `??`, or `if let` on the element's address where it is written, works there too (#678).
- Values that join keep the larger of their bounds in more forms: in an index inside a literal laid out (`&[t16[max(k, 9)], 1]`), in each element of an array a `let` starts with (after `let a = [x & 15, b]`, `a[1]` is a `u32#256`), and in a named struct and its fallback (`rs[y] ?? (a: x, n: 1)`, where `a` of the struct is a `u32#16`) (#654).
- A repeat in data costs what its one value does until its bytes are written: `data d = [1:u8; 30000000]` took the compiler 2.5 GB of memory (#688).
- **Breaking:** data a module can't hold is an error that says its size and the limit, where the compiler ran out of memory: at most 4 GiB of memory, 1 GiB of it bytes in the module, zeros at the end of a literal not counted, and 100000 data segments, as the WebAssembly JS API has it (#688).
- `[none as ?*u8]` is constant in `data`, as `[none]` is (#407).
- A length inferred from a literal with strings among bytes is the bytes it lays out: `size(&["ab"; 2])` for a `*[n]u8` is `size(4, …)`, where it was refused (#416).
- What a `let` computes into its variables is counted once among a function's 50000 registers: `let x: [49998]u8 = [0; 49998]` compiles, where about 25000 elements were the most (#401).
- The `data` suggested for a writable cell has its type written wherever the literal alone would have another, as in `data name: *mut u32 = mut 1:u16` (#433).
- A module `wabt` has no memory to assemble is an error that says so (#688).
- Fixed: a module checked and compiled twice from one parse could differ the second time, a string copied into data being read from address 0. What is parsed is no longer written to: `TypeCheckResult.writable` has the literals that are writable data with no `mut` written (#691).
- `none` given for a generic's type parameter takes the type the other arguments give it: `choose(none, p)` and `choose(p, none)` with `p: ?*u8` have `T = ?*u8`, where they were refused (#410).
- The error for an index that isn't known to be in range says what to write, `(as in xs[i] ?? v, or if let x = xs[i] { ... })`, where it said `(no optional type for u8)` (#427).
- `=>` in place of a block is told from a lambda by the `if` or loop it belongs to, also after a condition with blocks in it and on the next line (#396), `memory 0x1 0x2` says that `memory` takes one size (#398), and a `def` refused for the type written on its value has that one error (#397).
- A large value in registers is compiled in time linear in its size: `x = [1; 16000]` of a `[16000]u8` took over a minute, and a struct of thousands of fields, written by name or used field by field, many seconds (#702).

## 0.8.1

0.8.1 adds wasm's labelled blocks and branches (`do`, `break name`, `continue name`), inline functions and `--check-host`, and makes the idiomatic forms compile to no more bytes than the loops they stand for. [The 0.8.1 devlog post](https://encantis.revision.site/devlog/0.8.1.md) lists the changes, with a breaking changes list to migrate by.

### Features

- `do name { }` is wasm's `block`, and `loop name { }` a loop with a name: `break name` and `continue name` (with or without `when`) go to the `do` or loop of that name around them from any depth, as one `br` or `br_if`. An unnamed `do { }` is left by a plain `break`, which leaves the nearest `do` or loop; `continue` always goes to a loop. In the editor, a `break` or `continue` highlights the `do` or loop it goes to (and a `do` or loop its branches), its hover says where it goes, and a label goes to its definition, renames and completes. In the WAT, the compiler's own loop label `$next` is now `$__next`, so that no label of yours is hidden.
- `inline func` is back, with a meaning: each call of an inline function compiles to its body, put in at the call, with each argument evaluated once into a local, and no `call` (reference 3.5). It is checked once where it's declared, works as a generic, a method and a comptime function argument, and across modules, and emits no function unless the module exports it for the host. An inline function that calls itself, directly or through other inline functions, is an error. Hover says `inline func`, and the outline marks it inline.
- `encantis compile --check-host` (and `wasm`, `lib`, `run`, `test`) checks that each value the host gives, an export's parameter or an import's result, is of its type, and traps where it isn't. Without it nothing changes.
- `encantis lib --check-host` says in the README and the FFI header which ranges the library checks, and records the flag in the command it was written by (#617).
- `assert c` narrows as `if !c { unreachable }` does: after `assert i < 6`, `i` is a `u32#6` and indexes a `*[6]T` with no check, with the same wasm (#581).
- Names drop: a struct passes for the unnamed tuple of the same parts, `(dx: i32, dy: i32)` for `(i32, i32)`, in an assignment, a pattern assignment, an argument, a result, `as`, and where branches meet; its parts are not converted on the way (`(x: i8, y: i8) as (i32, i32)` is refused), names are never added, and two structs stay apart (#624).
- `min` of an unsigned type has the smallest range among its operands, a constant `K`'s being `#(K + 1)` (`min(n, 2:u32#8)` is a `u32#3`): `min(n, 8)` is a `u32#9`, so `a[..min(n, 8)] = 0` is one `memory.fill`, and `min(i, 2)` with `i: u32#4` is now a `u32#3` (#615).
- `K - x`, with `x` ranged below `N` and `K` at least `N - 1`, is a `#(K + 1)`: `s[31 - i]` in `for i in 32` needs no check (#590).
- A range copy takes a source whose elements pass for the range's with the same bytes: `p[0..n] = ropes` copies `[]Pt`s into a range of `?[]Pt`s, one `memory.copy` (#624). Each part has to lie alike, at the same offset and of the same type: `(u32#256, u8)` is no `(u8, u32#256)`.
- In an instance, a value parameter is the typed literal of its number: `comptime n: u32` given 8 is `8:u32` written by hand, so an instance is that function byte for byte. `n as u64` and `n to f64` with `n = 0xffffffff` compile, `let k = n` makes a `u32`, and `id(n)` infers `u32` (#600).
- A typed unsigned constant's range is its value: `5:u32` is a `u32#6`, so `let y: u8 = 5:u32`, `(head: 5:u32)` for a `u32#2147483649` field, `let s: i8 = 5:u32`, `data d: *[2]u8#4 = [3:u32, 2:u32]`, `Small(4:u32)` and `Ring(8:u32, T)` compile, and so does a `comptime n: u32` given 8 wherever `8:u32` would. One too large says its value: `cannot assign u32 to u8: 300 does not fit`. A signed one keeps its type's rules (#600).

### Smaller code

- A range fill or copy of elements wider than a byte tests that its bytes fit in 32 bits only where nothing bounds its count: a ranged end (`all[..n]` with `n: u32#8`, `n & 7`, a ranged field read through a pointer, a loop's index) or the length of the `*[N]T` it is a range of now does, so the fill is one `memory.fill` (#620). A `memory.fill` or `memory.copy` also reads a local count and address where they are, with no copies (part of #615).
- Two fills or copies of one count that nothing assigns between them test its bytes once: `a[..n] = 0` and then `b[..n] = 0` is one test (#615).
- A copy into a range whose end is its start plus the source's length, `p[at..at + s.len] = s`, compares no lengths, and neither does one of a `let` that holds the length (#625).
- A range of a many-pointer starts where its start computes: with 32-bit `a` and `n`, `w[a..a + n]` is `(w + a)[..n]`, the same slice and, in a release build, the same code, with no `select` for the null address. An empty fill of one that wraps to address 0 no longer traps, as `let q = w + a` then `q[..0] = v` didn't. A `for` over a range picks no address for an empty one (#576, #584, #625).
- `s[k] ?? d` reads the slice and the index where they are, with no copies, and `s[a..b] ?? d` is the test `if let` makes, then the range or `d` (#625, #584).
- `for i, x in xs` over a slice or a `*[N]T` is the count loop over `i`, each element read at the address plus `i` times its size, with no pointer stepped: it is the index loop written by hand. A slice walk without an index tests its length once and then at the bottom of each pass (#572, #589).
- A narrow field of a struct written whole from an `i64` (`P(v to u8, …)`) is stored with `i64.store8` and its kin, a narrow load widened to 64 bits is one `i64.load8_u` and its kin, and an `i64` masked already is not masked again by `to u8` (#604).
- `--check-host` checks are shorter: a `u32#1` is its own test, an enum of one variant checks its payload with no compare of its tag, and a `u128#N` or wider ORs the words that must be 0 and compares them once (#617). An imported function's one result that is checked where it comes in (a pointer, or any value with `--check-host`) is kept by a `local.tee`, two bytes fewer before binaryen.
- Arithmetic on typed constants and their conversions are folded: `3:u32 * 2`, `-(3:i32)`, `~0xff:u64`, `(3:i32) to f64`, `(1.0:f32) asbits u32` and a typed constant widened (`8:u32` where a `u64` is wanted) compile to the constant they make, rounded as wasm's instruction rounds it, as untyped ones do. Debug builds are smaller; release builds are unchanged (#600).
- A function whose body ends in `return x`, or a body with named results, ends in its value: no `(return)` and `(unreachable)` after it, two bytes less per function in a debug build. Release builds are unchanged, but for a module whose release is its unoptimized form, which is that much smaller (#605).

### Breaking

- **Silent value changes:** a `comptime n: u32` is a `u32` constant, no longer an untyped number, so it does what `8:u32` written by hand does. These still compile and give another value: arithmetic wraps in `n`'s type (`n + 1` at the maximum is 0; `-k` of a `comptime k: u32` given 3 is 4294967293); an untyped literal shifted by `n` is an `i32` and the count is masked (`1 << n` into an `i64` with `n = 40` was 1099511627776 and is 256); `n` beside a narrower operand is the wider operation (`x + n` with `x: u8` of 250 and `n = 10` was a `u8` add, 4, and is 260); `n << k` and `n * 100` are in `n`'s type, not the destination's (`n << k` into a `u64` with `n = 3`, `k = 40` was 3298534883328 and is 768; `n * 100` with a `comptime n: u8` of 200 into a `u32` was 20000 and is 32). To keep the old result, type the literal or convert first: `(1:i64) << n`, `(n as u64) << k`, `(n as u32) * 100`, `x + (n as u8)`.
- **Now refused:** `-> u32 => 1 << n` and `x & ((1 << n) - 1)` (an `i32` shift); an unsigned `n` beside a signed operand (`x + n`, `x < n` with `x: i32`); `n` beside a narrower operand, or in an `if` arm, into a narrower result; an untyped literal beside `n` that its type doesn't hold (`n + 300` for a `u8`, `n > -1` for a `u32`); a signed `n` passed on to an unsigned `comptime m`, refused at the declaration; a signed `n` where an unsigned type is wanted; a 64-bit `n` as a loop count, index or pointer step, and `as` below 32 bits of it; and `pow(e - 1, x)` at `e = 0`, which wraps and runs into the instantiation limit (#638). `x / n` with `n = 0` now traps when it runs, as `x / (0:u32)` does.
- `do` is a reserved word. Rename a variable, parameter, function or field named `do`.
- `inline` is a reserved word again. Rename a variable, parameter, function or field named `inline`.
- A name that ends a `break` or `continue` statement is its label. `loop { break x }` and `for i in 3 { continue i }`, a branch and then a name as a statement of its own, were accepted and are now `'x' names no do block or loop around this break`.
- The tag of an enum of two variants is tested as a bool: `if let At(i) = f()` costs what the `bool` of a `(bool, u32)` does. A tag no variant has, which only a host or bytes written as bytes can give, is the second variant; `--check-host` refuses one where it comes in (#625).
- A function type's value converts as an address does: to and from integers, also a type parameter of `int` (`f as T`), and never to or from a float (`f to f32` was accepted and is now `… a function type's value is no float — cast through u32, (f as u32) to f32`) (#600).

### Fixes

- `clz`, `ctz` and `popcnt` of a `comptime n: u64` counted in 32 bits (`clz(n)` with `n = 1` gave 31) and now count in 64 (63); `n >>> 1` with a `comptime n: i64` rotated in 32 bits and now rotates in 64 (#600).
- A range a comparison or an `assert` proves held where a write ran first: in `return v when c` (`c` runs before `v`) and in a repeat `[v; N]` (`v` runs N times), a write by a nested function in them now ends the range, as in a loop.
- The reference says what an assignment of several registers leaves where a part of the value leaves (`p = (3, if c { break } else { 4 })`): that part and those after it are not assigned, and those before it may be or not (#627).
- The formatter keeps the operands that go on inside a bracket at one level (`(x +` then `x +` then `x)`), not one more each line (#608).
- Formatting is idempotent where a line ends in an operator written without its space (`(x+`): a second pass changes nothing.
- `encantis run file.ents --help` gives `--help` to the program, as every argument after the file is, instead of printing the compiler's help (#617).
- `encantis wasm --size` without `-o` only measures, and no longer writes a `.wasm` beside the source (#622).

### Messages

- An assignment to a pattern of fields, `(a.owner, b.owner) = (b.owner, a.owner)`, says a pattern assigns variables only and shows the rewrite with `let` (#616, #595).
- An assignment through a view, a cast or a call's result shows the `let` to bind it with (`let v = view(F, p)`, then `v[..n] = 0`); `5 = x` and `f() = 1` say they are values, not places; and `(b) += 1` says to write `b += 1` (#616, #595).
- An import whose signature differs from the export's is reported at each import that writes it, also a second import of the same function in one file (#595).
- A fill of structs with `0` says the struct's zero to write: `fill value: cannot assign int(0) to P: a fill takes a P, such as (0, 0)` (#618).
- A variable that may be unassigned is said once, at its first read, and a `let` of a named result's name, or a result named like a parameter, no longer adds `may be unassigned` (the `let` clash now says to assign the result, `q = …`). A nested function's capture says it is taken where the function is declared (#605).
- Writing `none` to an unchecked element of a `[]mut ?[]T` says only that the index needs checking, with no second, wrong error about the element type (#624).
- A sum or comparison that mixes floats and integers names each integer operand at once (`a + b + c` names `b` and `c`), and `floor(x * n)` no longer adds a second error after the product's (#608).
- A conversion hint whose operand is too long to show says "write 'to' instead of 'as'" rather than naming an `x` that isn't there (#608).
- `0x41 + x - 10` that no longer fits a `u8` says to write the constant part first, `0x37 + x`, which keeps `x`'s range (#624).
- A conversion of a type parameter says a fix that holds for its class: `x as bool` says to compare, `x to ?*u8` says `x to *u8`, and `p to T` names `p` and `T` (#600).
- `copy(to: x)` and `import "env" (func to(x: u32))` say `'to' is a keyword`; an import in a group without its name says to write it; `x to u32 as u8` says to put the first conversion in parentheses (#600).
- The fixes messages suggest compile: `((x):u32) as u8` for an annotated name, a whole target type (`[*]u8`) and literal (`5.0e-2`), `(p as u32) != 0` for an address to bool and `p != none` for an optional one, a constant part first only where it fits the range, binding names that no name of the source has, and every operand of `a + b + a + c` that has to change; a pattern of fields suggests plain assignments where its values read nothing it assigns (`p.x = 1` and `p.y = 2`), binds only the values that do, and flattens nested patterns; a binding of a const cast is suggested as `as [*]mut u8`.

## 0.8.0

0.8 names each conversion by the wasm instruction it emits (`as`, `to`, `asbits`, `within`), lets a typed local wait for its value, and brings named results back. [The 0.8 devlog post](https://encantis.revision.site/devlog/0.8.md) lists every change, with a breaking changes list to migrate by.

- Typed locals can wait for a value. Named results return at a bare `return` or the end of a block. Both must be assigned on every path to a read.
- Breaking: `-> (x: T)` returns a `T`. Write `f()` where you used `f().x`, or use `-> ((x: T))` to keep the struct.
- Breaking: a result's name is a variable of a block body. A `let` of that name is `already declared` (assign it instead: `q = n / d`), and a result can't share a parameter's name.
- Breaking: `to`, `within` and `asbits` are new reserved words. The four conversion keywords are `as` (free: widening, sign changes, narrowing within 32 bits, pointer views), `to` (value conversion, including a free one, wrap to an integer or pointer, int ↔ float, float → int that traps out of range, f64 → f32), `asbits` (reinterpret) and `within` (saturating float → int).
- Breaking: integers never become floats implicitly. Write a float literal (`0.0`) or convert the integer explicitly (`n to f32` or `n to f64`).
- Breaking: the `num` class is removed. A type parameter that is added or divided is `comptime T: int` or `comptime T: float`, and takes that kind's literals without a cast (`let s: T = 0` for `int`, `let s: T = 0.0` for `float`). `num` is an ordinary name. `v0.7.0` still has it.
- `clz`, `ctz` and `popcnt` take a value of a type parameter of class `int`.

## 0.7.0

0.7 changes the language a great deal: forms removed, null pointers, nested arrays, type parameter classes and how types are inferred. [The 0.7 devlog post](https://encantis.revision.site/devlog/0.7.md) lists every change, with a breaking changes list to migrate by.

- Inlay hints show every type the compiler works out: a `let`'s, and now also a name a pattern takes by field, the names of `if let` and `elif let`, and an untyped `global` or `data`. Each is the type you could write there, and the program means the same with it written. Hover shows the same type, by the names its module gives it (`let p: Point`, `*mut Vec(Pt)`).
- Hover, Go to Definition, references and rename work inside a generic that nothing calls, and Go to Definition works on struct fields and on an import's path.
- Hover on a field reads `p.q: i32`, the outline shows struct fields with their types, and a banner comment (`// --- ... ---`) is no longer taken for a doc comment.
- A request made while a file is being checked waits for the check rather than answering nothing. Files that aren't open are re-read when they change on disk, and a file reached through a link is one module.
- Workspace symbols list each symbol once.
- Highlighting and completion follow the language: `none`, `extern` and the type parameter classes are coloured, and the removed keywords and builtins are no longer offered.
- Breaking: a name is one function. Two functions of one name, whatever their parameters, are an error at the second (`'hash' is already declared`). Give each its own name (`hash_u32`, `hash_bytes`), and pass the one a generic needs as a comptime function parameter.
- Breaking: the sets and maps of `lib/` are made with the key's hash and equality, which are part of their type: `hashset(u32, 4, hash_u32, eq_u32)` is a `*mut Set(u32, hash_u32, eq_u32)`, `map(Cell, u32, 4, hash_cell, eq_cell)` a `*mut Map(Cell, u32, hash_cell, eq_cell)`, and `s.add(k)`, `m.lookup(k)` find them there.
- Breaking: `if comptime` and `elif comptime` are gone.

## 0.6.0

- `if comptime C { ... }` and `elif comptime C`: an `if` decided when the program is compiled, of which only the branch taken is checked and compiled.
- A match arm can be `return`, `break` or `continue` on its own: `Fails => return 0`.
- Format Document writes a declaration's type after a colon and a space, `x: u32`, and keeps a typed value tight, `3:u32`. Hover and the outline show declarations the same way.

## 0.5.0

- Names have no hyphens: a name is letters, digits and `_`, and a `-` is always minus, so `n-1` is `n` minus 1 and `p.u32-1` is `p.u32 - 1`. Double-click and word moves stop at a `-`.
- Enums: hover, Go to Definition, references, highlight and rename for enums, their variants and payload fields, and their colouring.
- Nested functions: hover shows what one captures and writes, and Go to Definition, references, rename and the outline cover them.
- Highlight marks a type name before `=` or `=>` as a read, and the targets of `set` as writes.
- Format Document: optional types (`?[]u8`), a keyword after an index (`x[i] as u8`), a pointer type after brackets (`[]*u8`), `sizeof(T)`, an end-of-line comment's column, continued lines indented, and an assertion's prefix operator kept next to its operand.
- Hover and other lookups ignore words in comments and strings, and call a `data` block `data`.

## 0.4.0

- Rename a struct's field or a function's named result: where it is declared and wherever it is named (`p.x`, constructors, literals and patterns), a shorthand written out so its variable keeps its name. Refused where a value is given to another struct with the same fields, or where another file of the workspace would no longer check. Rename is no longer offered on the keyword a test's `data` starts with.
- Go to Symbol in Workspace (Ctrl+T) over the workspace's `.ents` files.
- Brackets and prefixes nest at most 128 deep, as the compiler now allows (it was 256, which the parser's stack did not always hold).
- Inlay hints: the inferred type of a `let` or `for` binding with none written, and the parameter name of a literal argument.
- Completion no longer offers a local of a block that has closed; after a `.` it offers `.*` on a pointer, the type puns (`.u32`, …) of a pointer, slice or array, and a tuple's unnamed fields (`.0`); a local just given a generic's result (`let v = vec(Cell, 4)`) has its fields and methods; and a struct's methods are no longer offered for another struct whose fields have the same names.
- The other uses of the name under the cursor are highlighted, its declaration and assignments as writes.
- A backtick closes itself and surrounds a selection, as a template string's quotes; `<` and `>` no longer do. Toggle Line Comment works in VS Code versions before 1.96.

## 0.3.1

- The WAT preview compiles again once typing stops for a moment, not on every keystroke: with a large program and `--release`, each key held VS Code up for up to a second.
- The preview's status bar is shown while a preview is visible, with the size of the one in front, and no longer stays after the preview is closed.
- A preview of a file with `#` or `?` in its name opens.
- Go to Definition on an import of another `.ents` file opens that file at its `export`, and the import's path is a link to the file.
- Completion: names in scope, builtins, types and keywords, and after a `.` fields and methods, also in a line that does not parse yet. Signature help.
- Rename, checked: a rename that would change what the program means is refused, with the reason. An exported function keeps its export name.
- Outline, breadcrumbs and Go to Symbol in Editor.
- VS Code for the Web reads a file's imports from the workspace, instead of checking each file on its own.

## 0.3.0

The first release on the Marketplace since 0.0.4, which had syntax highlighting only. The extension now runs the Encantis compiler in a language server:

- Diagnostics as you type, for a file and the `.ents` files it imports
- Hover with types, values and signatures; Go to Definition; Find All References
- Semantic highlighting
- Format Document (the formatter of `encantis fmt`)
- A live WAT preview, raw, flat or folded, optionally optimized as `encantis wasm -O` or `--release` optimize it, with the size of the binary
- Support for VS Code for the Web

Syntax highlighting follows the current language: `defer`, `host` types, `??`, `..`, `~`, optional types, `i512`/`u512`, and the `memzero` and `mul_hi` builtins. `input` and `output` are no longer colored as keywords.

Fixed since the 0.2.1 `.vsix` attached to the GitHub release: optimizing the WAT preview failed outside the machine that built the extension, and the WAT preview in VS Code for the Web was a placeholder.
