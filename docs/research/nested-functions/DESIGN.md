# Non-escaping nested functions: design

Issue #168, option 1 (the owner's decision). This document is meant to be enough to implement the feature from: the rules, the lowering, the messages, the reference text and the tests. It was written against `origin/main` at a8d09d4, and revised after two critiques (section 12 answers them point by point).

Rules are numbered (N1, N2, ...) so that code comments, tests and reviews can point at them. Every rule has an Encantis example and, where code is generated, the WAT it compiles to. Section 10 lists every choice the owner may want made otherwise.

## Contents

0. The feature in one page
1. Syntax (N1 to N4)
2. Scope and names (N5 to N10)
3. Captures (N11 to N19)
4. Lowering (N20 to N28)
5. Interactions (N29 to N42)
6. Errors and messages
7. Reference and grammar edits
8. Test plan
9. Implementation guide, file by file
10. Choices the owner may want otherwise
11. Risks, and bugs found on the way
12. Critique responses

---

## 0. The feature in one page

A `func` written as a statement inside a function body is a *nested function*. It is an ordinary function in every way but two: it can read and assign the variables of the functions around it, and it can be named only where it is seen. It is never a value.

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
```

It compiles to a module-level wasm function that takes the variables it uses as extra parameters and gives back the ones it assigns as extra results. The caller assigns those results back to its variables as soon as the call returns:

```wat
(func $count_over (param $xs_ptr i32) (param $xs_len i32) (param $limit i32) (result i32)
  (local $n i32)
  (local $x i32)
  ...
  (block $continue
    (call $count_over.note (local.get $x) (local.get $limit) (local.get $n))
    (local.set $n))
  ...
  (local.get $n) (return)
  (unreachable))
(func $count_over.note (param $x i32) (param $limit i32) (param $n i32) (result i32)
  (if (i32.gt_u (local.get $x) (local.get $limit))
    (then (local.set $n (i32.add (local.get $n) (i32.const 1)))))
  (local.get $n))
```

That is byte for byte the module written by hand with `note` at module level, `func note(x: u32, limit: u32, n: u32) -> (n: u32)`, declared right after `count_over` and called as `n = note(x, limit, n)` (verified with today's compiler: `probes/lifted/a.ents`). No memory, no table, no indirect call, no environment struct.

The whole design in twelve sentences:

1. `func` is a statement, allowed in every block of a body and of a test, nested to any depth (N1, N2).
2. Its name is seen from its declaration (itself included) to the end of the block that holds it: no forward calls, so no mutual recursion between nested functions (N5, N6).
3. Its name is new where it is declared and is its own in the whole function that declares it: it takes no module name and no name of a variable seen there, and no other variable or nested function of that function has it; inside it nothing hides an enclosing variable (N7 to N10).
4. It uses the variables seen where it is declared: parameters, named results, `let`s above it, and the variables of the loops, `if let`s and match arms around it. Defs, data and globals are module names, not captures (N11, N12).
5. Its captures and writes are computed at its declaration, from names alone: the variables seen there that its body names (the bodies nested in it included), and the captures of the nested functions and comptime function parameters seen there that its body calls or gives; it writes those it assigns, the same way (N13).
6. Captured variables are shared: by reference in meaning, copy-in/copy-out in the wasm, and the two agree because a variable has no address (N14, N15).
7. Arguments are evaluated left to right, then the captures are read, then the call is made, then the written captures are assigned back before anything else is evaluated; the object of a checked index or a range is evaluated before its index, as reference 4 says and as the compiler is fixed to do (N16).
8. Wherever the compiler asks whether code assigns a variable (range narrowing, a loop count read once), naming a function that writes it counts as assigning it, and a comparison's region includes the conditions it comes from (N18, N19).
9. In wasm it is `$outer.inner`, placed right after its function, in pre-order; parameters are its own then the captures, results its own then the written captures, both in a structural order (its own functions' variables outer first, then the hidden captures of an instance); a nested function that captures nothing is a plain function (N13, N20 to N24).
10. `return` leaves the nested function only; `break` and `continue` cannot leave it; a `defer` in it belongs to it; written captures are read for the return after its deferred expressions run, at every exit (N25 to N28).
11. It can be given for a comptime function parameter: the instance then takes the same captures as extra parameters and results and threads them through every call of the parameter (N29 to N33).
12. Taking it as a value is an error, so is exporting it, and the parse error for a lambda says to write a nested function (N38, N39, section 6). A function at the top of a test that uses the test's variables is a nested function of the test (N36).

---

## 1. Syntax

**N1. A function declaration is a statement.** The grammar adds `FuncDecl` to `Statement`:

```ohm
Statement = FuncDecl
          | LetStmt
          | SetStmt
          | ...                    (unchanged)
          | ExpressionStmt
```

`FuncDecl` is the module rule as it is, both alternatives (`typeFunc` for the refusal of N4). It goes first: `func` and `inline` are keywords, so no other statement can start with them and nothing that parses today parses differently. `TestItem` keeps its `FuncDecl` alternative before `Statement`; a function at the top of a test still parses through it, to the same node, and N36 decides what kind of function it is. After editing the `.ohm`, run `bun scripts/bundle-grammar.ts`.

AST: `Statement` gains `FuncDecl | TypeFuncDecl` (the existing node kinds; no new kind). `Block.stmts` may hold them. The semantic action for `Statement` passes the node through.

Both body forms work, and every signature form a module function has:

```ents
func scores(xs: []u32, bonus: u32) -> u32 {
  func plus(x: u32) -> u32 => x + bonus              // arrow body
  func best() -> (top: u32) {                         // block body, named result
    for x in xs { top = max(top, plus(x)) }
  }
  inline func twice(x: u32) -> u32 => x * 2           // inline: accepted, no effect (3.5)
  return twice(best())
}
```

**N2. Where it stands.** In any block of a function body: the body itself, a branch of an `if` or `if let` (also one whose value is used), a loop body, a match arm written as a block, the blocks of a deferred `if`, and the body of another nested function, to any depth. In a test's statements, at the top of the test (a test item, N36) or in any block inside it. An arrow body (`=> expr`) holds no statement, so it holds no nested function; `func` where an expression is wanted is the syntax error of section 6 (`a function is not a value: ...`). Nesting depth is bounded only by the parser's nesting limit (256 brackets, `MAX_NESTING`), since every level needs a `{`.

A function declaration in a loop body is one function, as a `let` in a loop body is one variable: it is not made again on each pass.

A `func` statement has no value. As the last statement of a block whose value is used it is a statement like a `let` (the block gives `()`), and it never ends a body that must return (`function 'f' can reach its end without returning a value` as for any other last statement).

An arrow body at the end of a line followed by a line that starts with `(`, `[`, `.` or an operator continues as any expression does (1.6). No rule of its own.

**N3. What is not declared in a body.** The other declarations stay syntax errors at their keyword (`def`, `data`, `global`, `type`, `enum`, `import`, `memory`, `test`, as today). `export` before a `func` in a body is a syntax error whose message says so (section 6).

**N4. Refused forms**, each a check error at the declaration, after which the function is still declared (so that its calls say nothing more):

| Form | Error |
|---|---|
| no name, `func(x: u32) -> u32 => x + 1` as a statement | `a function declared in a function body needs a name: func name(x: T) -> R => ...` |
| comptime parameters, `func pick(comptime T: type, a: T) -> T => a` | `a generic function is declared at module level, not inside a function` |
| a generic type, `func Box(comptime T: type) -> type => (v: T)` | `a generic type is declared at module level, not inside a function` |

The two generic messages mirror the test ones (`... not inside a test`, 12.4). In a test, the test messages stay as they are (a function anywhere in a test is "inside a test").

Why a statement and not a new expression form: a statement is how every other declaration in a body is written (`let`), it needs no new token, and keeping functions out of expressions is what keeps them from being values.

---

## 2. Scope and names

**N5. Where the name is seen.** A nested function is seen from the start of its declaration to the end of the block it is declared in, the blocks nested in that block included. So it can call itself (recursion), and it can call the nested functions declared before it whose blocks it is in. It is not seen before its declaration, and not after its block ends.

```ents
func f(n: u32) -> u32 {
  let a = twice(n)                       // not seen yet
  func twice(x: u32) -> u32 => x * 2
  if n > 3 {
    func half(x: u32) -> u32 => x / 2
  }
  return half(a)                         // its block has ended
}
```

```errors
'twice' is used before its declaration: a nested function is seen from its declaration to the end of its block
'half' is seen only in the block it is declared in
```

The two messages replace `unknown identifier 'twice'` where the function (or test) being checked declares a nested function of that name: the first where the use is before a declaration of the name whose block holds the use, the second otherwise.

**N6. No mutual recursion.** Two nested functions cannot call each other: the one declared first does not see the second. Write them at module level, with the shared state passed explicitly (or in globals). Justification: (a) it is the rule a `let` follows, so a reader finds every name above its use; (b) the board-builder port's 42 local functions had no forward or mutual call (checked: only self-recursion, `search` calling itself, and calls of earlier local functions such as `search` calling `bound`); (c) with it, every nested function calls only itself, functions declared before it and the functions it is nested in, so each one's capture sets can be computed at its declaration from sets already known (N13), with no fixed point. Section 10 gives the alternative (a run of consecutive `func` statements sees each other).

**N7. Which name it may take.** Its name is new where it is declared:

- not the name of anything the module declares: a function (one or several sharing the name), a generic, a global, a `def`, a `data` block, an import (a function or a global). In a test, what that test declares and is seen there counts as well (its `def`s, `data`, functions and imports, 12.4); what a test declares never counts outside it, so a test build and a build without tests accept the same nested names (the checker registers a test's functions in module scope, `testOnly`, and must leave those out of this check outside their test);
- not the name of a variable seen there: a parameter, a named result, a `let`, the variable of a loop, `if let` or match arm around it; in an instance, a comptime parameter's name;
- not the name of a nested function seen there;
- and not the name of anything else the function that declares it declares, anywhere in it (N8).

A function's name starts with a lower-case letter, as everywhere. A name with a builtin's (`min`, `max`, `abs`, ...) is allowed and replaces the builtin in the nested function's scope, with the warning `'max' replaces the builtin max in the body of 'f'` (the wording of the comptime function parameter's warning, 10), where `f` is the function whose body declares it.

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

Full messages: `'total' is already declared: a nested function cannot reuse the name of a global`, `'size' is already declared: a nested function cannot reuse the name of a function of the module`, `'n' is already declared: a nested function cannot reuse the name of a parameter`, `'keep' is already declared in 'f': a nested function's name is its own in the whole function that declares it` (N8). What follows "the name of" is the existing `takenName` wording (`a parameter`, `a named result`, `a variable in scope`, `a loop variable in scope`, `an if let binding in scope`, `a global`, `a def`, `a data block`, `a comptime value parameter`) plus `a function of the module`, `a generic function`, `an import` and `a nested function in scope`. (Another workflow is making "already declared" messages say where the first declaration is; the spec lines above match only the part after the colon, so they survive that change.)

Why no hiding of module names: a `let` cannot take a module name either (3.3), and a nested function is declared among the `let`s. A reader then knows that `search(x)` in a body is the module's `search` unless that body declares one, and nested names never meet overload resolution (a nested function has its name to itself, so its calls are checked argument by argument). Section 10 gives the alternative (hide, as a parameter hides a function).

**N8. Its name is its own in its whole function.** Let *F* be the function whose body declares the nested function `g` (a module function, a test's function, an instance, or another nested function). The names F declares itself — its parameters, its named results, its `let`s, the variables of its loops, `if let`s and match arms, and its nested functions, wherever in F they are declared, before `g` or after it, in `g`'s block or in another — hold `g`'s name once. The names declared inside F's nested functions are theirs, not F's (N9 covers them). The error is reported at the later of the two declarations in the source:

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
a nested function's name is its own in the whole function that declares it
a nested function's name is its own in the whole function that declares it
```

(`'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it`, at the loop variable; the same for `tick`, at the `let`.) Where the later declaration is the nested function and the earlier one is a variable seen there, N7's more precise message is given instead (`a nested function cannot reuse the name of a parameter`). Where the later one is a variable, this message is given whether or not the nested function is seen there: it replaces `'step' is already declared in this scope` for a `let`. Within F, then, a name means one thing, as a `let`'s does (3.3). Together with N9, nothing in a nested function's scope takes its name. A module function's name stays hideable by a loop variable as today.

The check needs F's own names before F's body is checked (a variable declared after `g` counts): the checker collects them by a walk of F's body that does not enter nested functions, once per function, when the first nested function of F is declared.

**N9. Names inside it.** A nested function's parameters, named results, `let`s and loop and `if let` variables follow the rules of a module function's, and one more: none may take the name of a variable of the functions around it that is seen at the nested function's declaration, nor of a nested function seen there. So a nested function never hides a variable it could capture, and every name in its body means one thing:

```ents
func f(x: u32) -> u32 {
  func g(x: u32) -> u32 => x + 1
  return g(x)
}
```

```errors
a parameter of a nested function cannot reuse the name of a parameter
```

(`'x' is already declared: a parameter of a nested function cannot reuse the name of a parameter`; for a named result, `a result of a nested function cannot ...`.) A parameter of a nested function can still have the name of a global, a function, an import or a data block of the module, which it hides in its body, exactly as a module function's parameter can (3.4); not a def's.

A name declared in the enclosing function *after* the nested function is not seen at the declaration, so the nested function's own variables may have it: in `func f() { func g() { let t: u32 = 1 }  let t: u32 = 2 }` the two `t`s are two variables.

**N10. How this fits `let` being function-scoped.** A `let` stays a variable of its function, seen from the `let` to the function's end (3.3), unchanged. A nested function is not a variable: it has no value to carry out of a block and nothing to be zero, so it is seen in its block only, which is also what makes it sound to capture the variables of a loop or an `if let` (N11): its whole scope lies inside theirs. Inside a nested function, `let` is function-scoped to that nested function. Within one function the names still mean one thing each: N8 gives a nested function's name to it alone in its whole function, as a `let`'s name is its own (3.3); only where the name can be *called* is narrower than the function (its block, N5).

---

## 3. Captures

**N11. What a nested function can use.** Everything a module function can, and the variables seen where it is declared:

- the parameters and named results of the functions around it;
- their `let`s declared above it (a `let` is seen to the end of its function, so one in an earlier sibling block counts, holding what it holds);
- the variables of the loops, `if let`s and match arms whose bodies hold the declaration (match-arm bindings once they bind anything; today a lower-case pattern binds nothing);
- inside a test, the test's variables (N36).

A variable declared after the nested function is not seen in it, even where the nested function is called after that variable:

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

(the message replaces `unknown identifier 'late'` where a function around the nested function declares a variable of that name after it).

**N12. What is not a capture.** Module names: globals (read and assigned as from any function, `global.get`/`global.set`), `def`s (their value), `data` blocks (their address), functions, imports; a test's `def`s and `data`. In an instance, a comptime value parameter (a constant there), a type parameter and a comptime function parameter (a function, N31). None of these becomes a parameter. A variable whose type has no default (one holding a plain host reference) is seen only in the block it is declared in (3.3), and that is checked on the reads in a nested function's body as on any read.

**N13. Captures and writes, exactly.** They are computed once, at the nested function's declaration, before its body is checked, from the names in its body and the sets of functions declared earlier. There is no fixed point, and nothing is recorded while bodies are checked. For a nested function `f`:

- *seen(f)*: the variables seen at f's declaration (N11), which belong to the functions around it. In an instance, the hidden captures (N30) have no name there and are not in seen(f).
- *Names in f's body*: every identifier written in f's body, the bodies of the functions nested in f included (a signature names types only), that stands for a value: an operand, a call's argument, a receiver, the root of an assignment target, a name in a `set` pattern, and the name of a shorthand argument or pattern (`(x:)` names `x`). Not names that stand for something else: a member after `.` (`p.x`, `x.g()`), a type, a label (`(a: v)` names `v`, not `a`).
- *uses(f)*: the variables of seen(f) whose name is among the names in f's body.
- *assigns(f)*: the variables of uses(f) that are, somewhere in f's body (nested bodies included), the root of an assignment target that *assigns its root*, or a name in a `set` pattern (`set x = v`, `set (x, y) = v`, `set (a: x) = v`, at any depth). A target `x s₁ s₂ ... sₖ` (a name followed by suffixes, grammar `LValue = ident AccessSuffix*`) assigns its root `x` when every suffix is a field `.f`, a tuple element `.0` or an index `[i]` taken of a value held in registers: a struct, a tuple or an `[N]T` held by value (the type of each step follows from `x`'s type alone). A suffix that goes through memory — `.*`, a type view `.u32`, a range `[a..b]`, or a field or an index taken of a pointer, a slice or a many-pointer — makes the target memory from there on, and the target then only uses its root. So `x = v`, `x op= v`, `p.x = v` (struct `p`), `b.arr[1] = v` (an array field of a struct held by value), `a[1][0] = v` (`a: [2][2]u32`) assign their root; `q.x = v` (`q: *mut Point`), `q.* = v`, `s[i] = v` (a slice), `s.p.x = v` (where the field `p` of the struct `s` is a pointer) use it only.
- *calls(f)*: the functions *g*, other than f, that are seen at f's declaration and are either nested functions or comptime function parameters, and whose name is written in f's body (nested bodies included) as a callee `g(...)`, the method of a method call `x.g(...)`, or the argument given for a comptime function parameter `sort(xs, g)`. By N5 and N6 each such g is declared before f, or encloses f, so its sets are known when f is declared (an enclosing function's are computed at its own declaration, before its body, f's included, is checked). A comptime function parameter `keep` counts as the function given for it in the instance being checked (N30): captures(keep) and writes(keep) are that function's.
- captures(f) = uses(f) ∪ ⋃ captures(g), and writes(f) = assigns(f) ∪ ⋃ writes(g), over g in calls(f). writes(f) ⊆ captures(f).

Because names are never hidden (N8, N9), a name in f's body that is the name of a variable seen at f's declaration always means that variable, also inside the functions nested in f, so the sets are a matter of names and scopes, not of types (only "assigns its root" looks at the root's type, which is known at the declaration). A method name `x.g()` with a nested `g` seen there is either that call or an error (a member of `x`'s type wins, and a called field is an error, 4.9), so counting it is never wrong for a program that checks.

The one difference from computing over calls alone: a variable named only in a nested function that `f` declares and never calls still counts for `f`. Such a function already gets `'h' is never used` (N20), so the cost is a parameter for a function the warning points at.

**Order.** The captures, and the writes, are listed in this order, which fixes the wasm signature:

1. First the variables of f's own chain of functions: the outermost function around f (a module function, a test's function or an instance), then each nested function between it and f, outer first; within one function, in the order its text declares them (parameters, then named results, then the variables its body declares, in source order). All of these are in one file, the file of f's outermost function.
2. Then, only inside an instance, the hidden captures that f reaches through the instance's comptime function parameters (directly, or through the functions in calls(f)), in the order of the instance's hidden captures (N30).

The order is structural: it never compares source offsets of two files, nor depends on where a generic is declared relative to its caller, nor on how the compiler numbers an instance's copy of its body.

Example: `add_twice` captures `total` through `add`, and writes it:

```ents
func tally(xs: []u32) -> u32 {
  let total: u32 = 0
  func add(x: u32) { total += x }
  func add_twice(x: u32) {
    add(x)
    add(x)
  }
  for x in xs { add_twice(x) }
  return total
}
```

captures(add) = writes(add) = {total}; captures(add_twice) = writes(add_twice) = {total}.

**N14. Meaning: the variables are shared.** A captured variable is the enclosing function's variable itself. A nested function reads it as it is when the read happens, and what it assigns is the variable's value from then on, in the enclosing function and in every nested function that uses it. A nested function calling another, recursion, and the enclosing function assigning the variable between two calls need no rule of their own: each read sees the last assignment.

**N15. Why copy-in/copy-out is that meaning.** The lowering (section 4) passes copies and assigns the written ones back after the call. The two agree because:

1. A local has no address (a value is held in registers, 9.1, and `&` of a variable is refused), so the only code that can read or write a captured variable is code that names it, and only code in its scope can.
2. While a nested function runs, the activation that owns the variable is suspended in a call; wasm runs one activation at a time. Every activation between the owner and the running code that names the variable holds a copy of it, received from its caller as an argument, and gives it back as a result when it returns, before its caller does anything else (N16). So the running activation's copy is always the latest value, and the suspended copies are never read before they are overwritten with it.
3. An activation that is not on that chain cannot name the variable: a module function cannot, and a new activation of the enclosing function (recursion) has variables of its own, as it would by reference.
4. Deferred expressions run at exits, innermost first, and the written captures are read for the return after the nested function's own deferred expressions (N27); so a deferred assignment is not lost.
5. A trap ends the whole call into wasm; nothing observes the variables after it either way.

**N16. Evaluation order.** A call of a nested function is evaluated as any call (4, Evaluation Order): its receiver, then its arguments, left to right, each once; then the captured variables are read, in their order (N13); then the call is made; then the written captures are assigned back, before anything after the call in the expression is evaluated. With 4.5's `x op= v` as `x = x op v` (target read first), this gives:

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

(Values checked with hand-lifted twins under today's compiler, `probes/lifted/c.ents`.) `&&`, `||`, `??`, `if` and `match` evaluate a call only where they evaluate their operand, and the write-back is inside it. An argument passed explicitly is a copy as always: in `f(n)`, where `f` also captures `n` and assigns it, `f`'s parameter keeps the value `n` had at the call.

**The object before its index.** Reference 4 already says that an expression is evaluated left to right; for `xs[i]` and `xs[a..b]` that is the object `xs`, then the index (the bounds `a`, then `b`). Today's codegen breaks this for the checked forms: `xs[e] ?? d` (`coalesceIndexToWat`), `if let v = xs[e]` (the index path of `ifLetToWat`), an optional `&xs[e]` (`addressOfIndexToWat`) and a range `xs[a..b]` (`sliceToWat`) evaluate the index into a temporary, or keep the object's `local.get`s as they are, and read the object's registers after the index or bounds. When the index assigns the variable the object reads, the result differs from left to right. That needs an `if` used as a value in the index today (the soundness critique's probes, not kept here: `s1.ents`: `s1(5)` is 60 where left to right gives 999, `s3(5)` is 5 where it gives 8; `s2.ents`: `first_of_old(0)` is 1, not 3), and nothing more than a call of a nested function with nested functions. Copy-in/copy-out agrees with sharing only if the order is the stated one, so this work fixes the lowering:

- In those four places the object is evaluated first, into the temporaries that already exist (`__coal_ptr_`/`__coal_len_`, `__iflet_ptr_`/`__iflet_len_`, the range's `__sl_p_`/`__sl_n_`) or, for `&xs[e]`, into two new scratch locals; then the index (the bounds).
- The codegen keeps today's instructions where the two orders cannot differ, decided on the WAT text with the helpers it has: (a) the object's WAT is droppable (`isDroppable`: no call, set, store, load, trap or control flow), the index's WAT sets none of the locals the object reads (`setsLocalOf`), and, where the object reads a global (`readsGlobal`), the index makes no call and sets no global; or (b) the same with the object and the index swapped. A capturing call's write-back is plain `local.set`s in the WAT (N23), so `setsLocalOf` sees it.

Under (a) and (b) every example compiles to the same bytes: the examples' checked indexes with a call in the index (`pairs[stored(1)] ?? (0, 0)` in `examples/types/match-subject.ents`, `trie[at + 1 + popcnt(...)]` in `examples/data/trie/trie.ents`) have a data block or a variable as the object. The implementer confirms it with `golden.test.ts`. The language rule is reference 4's and needs no change; one sentence makes it explicit there (section 7, edit 7), and spec example E23 pins it:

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

**N17. Kinds of variables.**

- *Parameters and named results* of the enclosing function are variables like any other (a parameter is the function's copy, 3.4). A nested function that assigns a named result of its enclosing function changes what that function returns, as an assignment in its body would.
- *Loop variables* can be assigned in a nested function exactly as in the loop's body (5.2): assigning a count loop's variable changes the passes that follow; an element loop's element is a copy. The checks are the same: a `u32#N` loop variable takes only values below `N`.
- *`if let` bindings* likewise; the binding is seen in the first branch only, so a nested function using one is declared and called in that branch.
- *Register-flattened values* (structs, tuples, `[N]T` held by value, slices, wide integers): captured whole, as their parts, in the order of their parts (`$p_x $p_y`, `$s_ptr $s_len`, a `u128` as two `i64`). A nested function that uses or assigns one part captures or writes the whole variable (N13 is about variables, not parts), whatever path through registers the assignment takes (`b.arr[1] = 9`, `a[1][0] = 7`, N13's "assigns its root").
- *Pointers*: the pointer is the captured value; writing through it writes memory and is no write of the variable.
- *Host references*: an `externref` parameter or result, as any value of their type.

```ents
type Point = (x: i32, y: i32)

data cells = [7:u32, 8, 9]

// 0, 3, 6 and 9: every third index below n
func thirds(n: u32) -> (count: u32) {
  for i in n {
    func skip() { i += 2 }               // assigns the loop's counter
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

func walk(steps: u32) -> Point {
  let p = Point(0, 0)
  func step() {
    p.x += 1                             // p is captured as its two fields
    p.y -= 1
  }
  for i in steps { step() }
  return p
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

`$walk.step` is `(param $p_x i32) (param $p_y i32) (result i32 i32)`, and its call is `(call $walk.step (local.get $p_x) (local.get $p_y)) (local.set $p_y) (local.set $p_x)`.

**N18. Narrowing sees assignments made by calls, and in conditions.** 2.2's rule "a comparison does not narrow a variable that is assigned anywhere in the region it covers" (`withNarrowing`, `assignsVariable` in checker.ts) becomes, exactly:

> **The region.** A comparison narrows a variable in some code, and its *region* is that code together with every condition the bounds come from:
>
> - `if c { T }`, and the first branch of an `if` with `elif` or `else`: the bounds from `c` true hold in `T`; the region is `c` and `T`.
> - The `k`-th `elif cₖ { Tₖ }` of an `if c₀ ... elif c₁ ...`: the bounds from `c₀ ... cₖ₋₁` false hold in the `elif` (its condition and branch), and those from `cₖ` true in `Tₖ`; the region is `c₀ ... cₖ` and `Tₖ`.
> - `else { E }`: the bounds from every condition of the chain false hold in `E`; the region is every condition of the chain and `E`.
> - A guard, an `if c { ... }` whose branch always exits, and `return when c`, `break when c`, `continue when c`: the bounds from `c` false hold in the rest of the block; the region is `c` and the rest of the block.
>
> **Assigns.** A region assigns a variable `x` when
>
> 1. `x` is, somewhere in the region, the bodies of the functions declared in it included, the root of an assignment target that assigns its root (N13), or a name in a `set` pattern; or
> 2. the region writes, as a callee, the method of a method call or the argument given for a comptime function parameter, the name of a nested function or comptime function parameter `g` seen there with `x` in writes(g) (N13).
>
> A comparison does not narrow a variable its region assigns.

Both parts are known when the region is checked: part 1 is a walk of the region's syntax, and part 2 reads sets computed at declarations, which come before the region or inside it before the name. A region in `f` that calls `f` itself reads writes(f), computed at f's declaration before f's body was checked. writes(g) holds only variables seen at g's declaration, never g's own, so a recursive call does not assign the variables of the activation that makes it, as for a module function. This is the same rule as N13's and N19's: one definition of what a call assigns, exact, with no separate syntactic approximation. As narrowed variables are unsigned integers, only the bare forms (`x = v`, `x op= v`, a `set` pattern) and part 2 ever apply to them; the full "assigns its root" definition is shared so that the three uses cannot drift apart.

The conditions are part of the region because code later in the same condition runs after the comparison: in `if i < 4 && far()`, `far` runs after `i < 4` and before the branch. Counting an assignment that comes before the comparison (`if reset() && i < 4`) is over-cautious, but it is simple to state and rare. The same hole exists today without nested functions, with an `if` used as a value inside a condition (the soundness critique's probe `n1.ents`, not kept here: three functions pass `check` and trap with an out-of-bounds load); the new helper closes it for them too (choice 12, section 11).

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

Without this rule `buf[i]` would load from `buf + 400` (or `buf + 400000`) unchecked. Note that today's `assignsVariable` also misses `set (i, j) = ...` (a pre-existing hole, section 11); the helper written for this rule covers it.

**Into a nested function's body.** A nested function's body is checked where it stands, with the narrowings in effect there: a comparison that narrows a variable in code holding a nested function's declaration narrows it in that function's body too, as in any code of its region. This is sound: the function is seen only in its block, which lies in the narrowed code (N5), so it runs only while that code runs; and the region assigns the variable nowhere, the bodies of the functions declared in it and every function it names included. A recursive call of the nested function, or a comptime function parameter given it, runs inside the region too.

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

test "narrowing reaches into nested functions" {
  assert total() == 10
  assert at(2) == 3
  assert at(9) == 0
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
```

```errors
runtime index on *[4]u32 requires 'if let' or '??'
```

The checker keeps the narrowing stack as it is when it enters a nested body (it resets the loop depths, N26, not the narrowings). Section 10 gives the alternative (narrowing stops at a function's boundary).

**N19. A loop count is read once.** 5.2's "the count is evaluated once, before the loop" holds with nested functions: the codegen's `mayChange` (which lets a steady count be re-read instead of copied) must also be true where the body names a function that writes the variable, by N18's part 2 (a callee, a method or a comptime argument naming a nested function or comptime function parameter `g` with the variable in writes(g)). A call of an instance that threads a nested function's writes is covered, since the call names the nested function as its argument. `makesCall` already covers globals. The direct part of `mayChange` stays as it is (`assignedRoot`, which follows fields only): a count that may be re-read is a field path of a variable (`steadyRead`), never an array element, so an assignment through an index of a register array cannot change it, and keeping it keeps every example's bytes.

```ents
func passes(n: u32) -> u32 {
  let runs: u32 = 0
  func stop() { n = 0 }
  for i in n {
    runs += 1
    stop()                               // the count was read once, before the loop
  }
  return runs
}

test "a loop's count is read once" {
  assert passes(3) == 3
}
```

---

## 4. Lowering

**N20. One wasm function, named after its path, placed after its function.** Each nested function is one wasm function of the module, checked and compiled once (once per instance of a generic that holds it, N34). Its WAT name is the name of the function that declares it, a `.` and its own name: `$count_over.note`, `$count_over.note.sum` for one nested in `note`, `$hash:u64.mix` in one of several functions sharing a name, `$over<u32>.big` in an instance, `$test_name.helper` in a test's statements, `$__test_group_helper.inner` in a function a test declares. The name is checked against the names taken (`keyedName`'s `taken`), since watSafe spells a space in a type as `.`. As with every WAT name, the spelling is not part of the language and does not reach the `.wasm` file (3.4).

In the output, the nested functions of a function follow it directly, in source order, each followed by its own nested functions (pre-order). So `func a() { func b() { func c() } func d() }` is emitted `a, a.b, a.b.c, a.d`, not `a, a.b, a.d, a.b.c`. Function order fixes the wasm function indices, so spec example E21 pins it with a same-wasm twin:

```ents
export func a() -> u32 {
  func b() -> u32 {
    func c() -> u32 => 1
    return c()
  }
  func d() -> u32 => 2
  return b() + d()
}
```

```ents same-wasm
export func a() -> u32 {
  return b() + d()
}
func b() -> u32 {
  return c()
}
func c() -> u32 => 1
func d() -> u32 => 2
```

Every nested function is emitted, called or not, as every module function is (3.4); one that nothing calls or gives gets the warning `'f' is never used`.

**N21. Parameters.** Its own parameters, as a module function's (flattened as always), then one parameter for each register of each captured variable, in the order of N13. Inside it, a captured variable is that parameter: named as the variable's locals are in the enclosing function (`$n`, `$p_x`), claimed through `claimLocals` so a clash takes a prefix.

**N22. Results.** Its own results, then one result for each register of each written capture, in the order of N13. A captured variable that is only read adds no result.

**N23. Calls.** A call of a nested function with captures is a direct `call`:

1. its arguments as any call's;
2. then `local.get` of each register of each capture, in order (inside a nested function or an instance these are its capture parameters);
3. `call $outer.f`;
4. then `local.set` of each register of each written capture, last register first (the results come off the stack last first);
5. what is left on the stack is the call's own results, as for any call.

As a statement (an expression statement, the expression of a `defer`), the sequence is emitted as it is, followed by a `drop` for each own result, as any discarded call. Where the call is a value inside an expression and writes a capture, the sequence is wrapped in `(block (result <own result types>) ...)` so that it is one expression with the call's own results (the codegen already wraps a host call this way, `callToWat`). A call that writes no capture needs no block: it is a call with more arguments.

The write-back is emitted as plain `local.set` instructions of the captured variable's locals, in the WAT text of the call. The codegen's text-based analyses then see it as they see any assignment: `useTwice` (a builtin operand read twice), `setsLocalOf` (an assignment's address), `isRepeatable`/`EFFECTS`.

`order()` from N16:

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
    (local.get $n)) (return)
  (unreachable))
(func $order.bump (param $n i32) (result i32 i32)
  (local.set $n (i32.add (local.get $n) (i32.const 1)))
  (local.get $n) (local.get $n) (return)
  (unreachable))
(func $order.show (param $a i32) (param $n i32) (result i32)
  (i32.add (i32.mul (local.get $a) (i32.const 100)) (local.get $n)))
```

**N24. No captures, no cost.** A nested function whose captures (N13) are empty compiles as the same function written at module level: no extra parameter or result, and its calls are plain calls. It is still named `$outer.f` and placed after its function.

```ents
export func area(w: u32, h: u32) -> u32 {
  func double(x: u32) -> u32 => x * 2
  return w.double() * h
}
```

```ents same-wasm
export func area(w: u32, h: u32) -> u32 {
  return double(w) * h
}
func double(x: u32) -> u32 => x * 2
```

**N25. Exits.** At every exit of the nested function, its own results are given exactly as a module function gives them, in the same order relative to its deferred expressions, and then the registers of the written captures (`local.get` of its capture parameters), always last. The complete order at each exit:

- `return v`: `v` is computed; the deferred expressions of every open block run, innermost first; the written captures are read; `return` (the value first, 5.3; the captures last, N27).
- A bare `return` with named results: the named results are read; the deferred expressions run; the written captures are read; `return`. (The named results are read before the deferred expressions, as at a module function's bare `return` today: the known bug of 5.3, unchanged. The captures are read after them, so a deferred assignment of a captured variable is not lost.)
- The end of a block body: a trailing value, if there is one, is computed and fills the named results; the deferred expressions of the body run; the named results are read; the written captures are read. With an unnamed result the body ends in `(unreachable)` as today, since every path returned. (Today a module function runs its deferred expressions before it reads its named results at the end of its body, and after reading them at a bare `return`: the soundness critique's probe `d1.ents`, not kept here, gives `d1()` 7 and `d2()` 1. A nested function does the same.)
- An arrow body: its value is computed (an arrow body holds no `defer`); the written captures are read.

Spec example E24 pins the end of a body:

```ents
// g's named result is read after its deferred if, and so is the n it writes
export func outer() -> u32 {
  let n: u32 = 0
  func g() -> (r: u32) {
    defer if true {
      r = 7
      n = 5
    }
    r = 1
  }
  return g() * 10 + n
}

test "the end of a nested function's body runs its deferred expressions first" {
  assert outer() == 75
}
```

`return` in a nested function leaves the nested function only, never the function around it, and runs only the nested function's deferred expressions. Its value is checked against the nested function's own result type: `return needs a value: the function returns u32` and `cannot assign int(1) to ()` as for any function.

**N26. `break` and `continue` cannot cross it.** A nested function is a function of its own: a `break` or `continue` in it acts on its own loops, and one outside them is an error even where the function around it is in a loop:

```ents
func f(n: u32) -> u32 {
  for i in n {
    func stop() { break }
  }
  return 0
}
```

```errors
cannot break out of a nested function
```

(`cannot continue out of a nested function` for `continue`; the wording of `cannot break out of a deferred expression`.) The checker resets `loopDepth` and `deferLoopDepth` for the nested body and reports a `break` or `continue` at depth 0 there. A `break` outside every loop of a module-level function stays the known bug of 5.3: not fixed here.

**N27. `defer` in a nested function.** A `defer` in a nested function belongs to the nested function's block, as in any function: it runs when that block exits, also at a `return` of the nested function, never at the enclosing function's exits. The written captures are read for the return after the nested function's deferred expressions have run, at every exit (unlike named results at a bare `return`), so a deferred assignment of a captured variable is seen by the caller. A deferred expression in the enclosing function may call a nested function seen at the `defer`; it is emitted at each exit as any deferred call. A nested function declared inside a deferred `if`'s block is allowed and changes nothing: deferred code is emitted at each exit, the nested function once.

`defer` takes an expression (an assignment is a statement, 5.3), so a deferred write of a captured variable is a deferred call of a nested function that assigns it, or a deferred `if` whose block assigns it:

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

`work` captures and writes `n`, itself and through `bump`. At `return n` the value 1 is computed, then `bump()` runs (with `work`'s copy, which becomes 11), then `work` returns 1 and 11, and `later` assigns 11 to `n`. By reference the result is the same, 111. In WAT, `work`'s `return` is `(local.get $n) (call $later.bump (local.get $n)) (local.set $n) (local.get $n) (return)`.

**N28. Named results of the nested function itself.** As for a module function (3.4): they are its own variables, zero on entry, given back first; a result named like one of its parameters is that parameter. They cannot take the name of a variable it could capture (N9). A `let` without a value in a nested function starts at zero on every call (a fresh activation), unlike a `let` in a loop body; a `mut` or `&` literal in it is one cell for the nested function (one per instance of a generic that holds it), kept from call to call, as in any function.

A second complete example, recursion with written captures that are the enclosing function's named results. It compiles to the same bytes as its hand-lifted twin (checked: the WAT of `probes/lifted/c.ents`'s `climbs` and `climbs_walk` is exactly N23 and N25):

```ents
// The number of ways to climb n steps one or two at a time, and how many calls finding them took
export func climbs(n: u32) -> (ways: u32, calls: u32) {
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
}

test "a recursive nested function" {
  let ways, calls = climbs(4)
  assert ways == 5
  assert calls == 12
}
```

```ents same-wasm
// The number of ways to climb n steps one or two at a time, and how many calls finding them took
export func climbs(n: u32) -> (ways: u32, calls: u32) {
  set (ways, calls) = walk(n, ways, calls)
}

func walk(left: u32, ways: u32, calls: u32) -> (ways: u32, calls: u32) {
  calls += 1
  if left == 0 {
    ways += 1
    return
  }
  set (ways, calls) = walk(left - 1, ways, calls)
  if left >= 2 { set (ways, calls) = walk(left - 2, ways, calls) }
}

test "a recursive nested function" {
  let ways, calls = climbs(4)
  assert ways == 5
  assert calls == 12
}
```

```wat
(func $climbs (param $n i32) (result i32 i32)
  (local $ways i32)
  (local $calls i32)
  (call $climbs.walk (local.get $n) (local.get $ways) (local.get $calls))
  (local.set $calls)
  (local.set $ways)
  (local.get $ways)
  (local.get $calls))
(func $climbs.walk (param $left i32) (param $ways i32) (param $calls i32) (result i32 i32)
  (local.set $calls (i32.add (local.get $calls) (i32.const 1)))
  (if (i32.eq (local.get $left) (i32.const 0))
    (then (local.set $ways (i32.add (local.get $ways) (i32.const 1)))
          (local.get $ways) (local.get $calls) (return)))
  (call $climbs.walk (i32.sub (local.get $left) (i32.const 1)) (local.get $ways) (local.get $calls))
  (local.set $calls)
  (local.set $ways)
  (if (i32.ge_u (local.get $left) (i32.const 2))
    (then (call $climbs.walk (i32.sub (local.get $left) (i32.const 2)) (local.get $ways) (local.get $calls))
          (local.set $calls)
          (local.set $ways)))
  (local.get $ways)
  (local.get $calls))
```

---

## 5. Interactions

### Comptime function parameters (8.6)

**N29. A nested function can be given.** 8.6's list of what a comptime function parameter's argument may be gains: "the name of a nested function seen at the call". Its type is its own signature, matched exactly as any function's (captures are not part of a function's type). It decides type parameters as any function does. Everything else stays refused: an expression, a lambda (a syntax error, section 6), a generic, a builtin, a name several functions share. A function declared in a test can be given too (N37), so this list has no exception for tests.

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

// Sorts xs by distance from center, and says how many comparisons that took
export func by_distance(xs: []mut i32, center: i32) -> u32 {
  let compared: u32 = 0
  func closer(a: i32, b: i32) -> bool {
    compared += 1
    return abs(a - center) < abs(b - center)
  }
  xs.sort(closer)
  return compared
}

data nums = mut [5:i32, -1, 8, 3]

test "a nested function given for a comptime function parameter" {
  assert by_distance(nums, 4) == 6
  assert nums[0] == 5 && nums[1] == 3 && nums[2] == 8 && nums[3] == -1
}
```

**N30. The instance threads the captures.** An instance of a generic is given, for its comptime function parameters p₁, ..., pₖ (in the order the generic declares them), functions with captures C₁, ..., Cₖ (empty for a module function or a function of a test that captures nothing). Its *hidden captures* are C₁ in its order (N13), then the variables of C₂ not already listed, in C₂'s order, and so on to Cₖ: one copy of a variable that two functions capture. Its *hidden writes* are those hidden captures that some given function writes, in the same order. Then the instance is lowered as a function that captures those variables:

- parameters: its own non-comptime parameters, then a parameter for each register of each hidden capture;
- results: its own results, then a result for each register of each hidden write;
- inside it, a call of the comptime parameter `before(a, b)` (or `a.before(b)`) is the call of the function given (N23), with the hidden capture parameters as its captures and the write-back into them;
- a call in its body of an instance that is given one of its comptime parameters (passed on), or of itself recursively, is a call of a function with captures: the hidden captures are passed and written back the same way;
- a nested function declared in the generic's body that calls the comptime parameter, or gives it on, captures the hidden captures it needs: by N13, the comptime parameter counts as the function given for it, so its captures and writes join the nested function's (they are the instance's parameters there, and come after the nested function's own chain's variables, N13's order);
- at every exit, the hidden writes are given back after its own results (N25);
- every call of the instance, in the function that gave the nested function, passes the captures and assigns back the writes (N23).

The hidden captures are found from the functions given, never from the instance's body, so the threading needs no fixed point across instances: captures(f) is known at f's declaration (N13), so an instance's hidden captures are known when the instance is asked for, whatever order instances are checked in. That holds for a nested function declared in an instance too (it is declared while that instance's body is checked, before any instance it is given to is asked for). Example of the order, with a nested function of an instance that captures both kinds:

```ents
func count_if(comptime T: type, xs: []T, comptime keep: (T) -> bool) -> (n: u32) {
  for x in xs {
    if keep(x) { n += 1 }
  }
}

func count_seen(comptime T: type, xs: []T, comptime keep: (T) -> bool) -> u32 {
  let seen: u32 = 0
  func k2(x: T) -> bool {
    seen += 1
    return keep(x)                       // through keep: the caller's limit
  }
  return xs.count_if(k2) + seen
}

export func over_limit(xs: []u32, limit: u32) -> u32 {
  func big(x: u32) -> bool => x > limit
  return xs.count_seen(big)
}
```

`count_seen<u32|over_limit.big>` has the hidden capture `limit` (big's). Its `k2` captures `seen` (its own chain: the instance) and then `limit` (hidden): `(param $x i32) (param $seen i32) (param $limit i32) (result i32 i32)`, giving back `seen`. `count_if<u32|count_seen<u32|over_limit.big>.k2>` has k2's captures as its hidden captures, `seen` then `limit`, and gives back `seen`. The same holds if `count_seen` is in another module (N33): the order never compares the two files.

Spec example E25 (in 8.6) pins a nested function of a generic that calls the comptime parameter, the case where N13 follows a comptime function parameter to the function given for it:

```ents
func each_twice(comptime visit: (u32) -> (), xs: []u32) {
  func both(x: u32) {
    visit(x)
    visit(x)
  }
  for x in xs { both(x) }
}

export func total_twice(xs: []u32) -> u32 {
  let total: u32 = 0
  func add(x: u32) { total += x }
  each_twice(add, xs)
  return total
}

test "a nested function of a generic calls the function given for its parameter" {
  assert total_twice([1, 2, 3]) == 12
}
```

In `each_twice<total_twice.add>`, captures(both) = captures(visit) = captures(add) = {total}, and both writes it: `$each_twice<total_twice.add>.both` is `(param $x i32) (param $total i32) (result i32)`.

```wat
(func $sort<i32|by_distance.closer> (param $xs_ptr i32) (param $xs_len i32) (param $center i32) (param $compared i32) (result i32)
  (local $p i32) (local $i i32) (local $x i32) (local $j i32)
  ...
  (br_if $break (i32.eqz (if (result i32) (i32.gt_u (local.get $j) (i32.const 0))
    (then (block (result i32)
            (call $by_distance.closer (local.get $x) (i32.load ...) (local.get $center) (local.get $compared))
            (local.set $compared)))
    (else (i32.const 0)))))
  ...
  (local.get $compared))
(func $by_distance (param $xs_ptr i32) (param $xs_len i32) (param $center i32) (result i32)
  (local $compared i32)
  (local.set $compared (i32.const 0))
  (call $sort<i32|by_distance.closer> (local.get $xs_ptr) (local.get $xs_len) (local.get $center) (local.get $compared))
  (local.set $compared)
  (local.get $compared) (return)
  (unreachable))
(func $by_distance.closer (param $a i32) (param $b i32) (param $center i32) (param $compared i32) (result i32 i32)
  (local.set $compared (i32.add (local.get $compared) (i32.const 1)))
  (i32.lt_s (select ...) (select ...)) (local.get $compared) (return)
  (unreachable))
```

(The instance stands where `sort` is declared, its instances in name order as today, 8.4; `by_distance.closer` after `by_distance`.) The hidden capture parameters are keyed inside the instance by the variable's identity (its declaration), never by its name: the generic's body may have a variable of the same name, and `claimLocals` gives the parameter a prefixed WAT name then (`$_1_center`).

**N31. Instance identity and keys.** 8.4's rule holds: two instances are one when their comptime arguments are equal, and a function given is equal only to itself. A nested function is identified by its path name (N20): the key of `xs.sort(closer)` is `i32|by_distance.closer`, and the instance is `$sort<i32|by_distance.closer>`, labelled `sort(T = i32, before = by_distance.closer)` in messages and hovers. Two calls that give the same nested function (two calls in its scope, or one in a loop) share one instance; two nested functions are two instances whatever their bodies, as two module functions are. The hidden captures are a function of the arguments, so the key needs nothing more. In an instance of a generic, a nested function of that instance is `over<u32>.big`, so each instance of the enclosing generic makes its own instances of the generic it gives the function to.

**N32. A generic's body never finds a nested function of the call site.** A call in an instance's body is resolved among its module's functions and then among the site's plain functions (8.8); a nested function of the call site (of a function that asked for the instance) is neither, and reaches the instance only as a comptime argument. Nested functions declared in the generic's own body are found there as in any body (N34).

**N33. Across modules.** A nested function given to a generic another module declares is given as a module function of this module is (8.8): the instance, owned by the generic's module, calls it by its extern name (`by_distance.closer@main`), and its hidden captures and writes come from this module's check result, in N30's order (which compares no offsets across the two files). Spec examples cannot cover this (an example that imports a source file is not compiled), so it is pinned by a loader unit test (section 8).

Recursion and instantiation: a generic whose instance declares a nested function and gives it to the same generic asks for a new instance at each level, since each instance's nested function is a function of its own:

```ents
func start() { }
func grow(comptime f: () -> ()) {
  func again() { f() }
  grow(again)                            // grow<start>, grow<grow<start>.again>, ...
}

export func go() { grow(start) }
```

```errors
too many nested instantiations (64) while instantiating 'grow'
```

8.4's limits stop it as they stop a type argument that grows: the key grows by about eleven characters a level, far below the key-growth limit at depth 64, so the depth error is the one (the implementer pins it with a unit test). A nested function given to the generic that its own body calls with it (`each(children, visit)` inside `visit`) is the same instance each time: no growth.

### Generics

**N34. Nested functions in a generic.** A generic's body may declare nested functions (not generic ones, N4). They are part of the body: each instance has its own copy, substituted like the rest (`bindTypes`), checked with the instance, named `$over<u32>.big`. They may use the generic's type and value parameters in their signatures and bodies, and they may call the generic's comptime function parameters (N30's case). A generic nothing instantiates has no nested functions in the output, as it has no body there.

```ents
func count_if(comptime T: type, xs: []T, comptime keep: (T) -> bool) -> (n: u32) {
  for x in xs {
    if keep(x) { n += 1 }
  }
}

func over(comptime T: type, xs: []T, limit: T) -> u32 {
  func big(x: T) -> bool => x > limit
  return xs.count_if(big)
}

data small = [1:u32, 5, 9]
data wide = [0.5, 2.5]

test "each instance of a generic has its own nested functions" {
  assert over(small, 4:u32) == 2
  assert over(wide, 1.0) == 1
}
```

`over<u32>` holds `over<u32>.big` (captures `limit`, reads only), and calls `count_if<u32|over<u32>.big>`, which takes `limit` as one more parameter and gives back nothing more.

### Method-call syntax

**N35. `x.f()` with a nested `f`.** 4.9 unchanged: a member `f` of `x`'s type wins; otherwise `x.f(a)` is `f(x, a)`, and `f` is found as any name is, so a nested `f` seen there is called, its captures after the arguments (N16, the receiver first). A comptime function parameter's argument is written in the method form too (`xs.sort(closer)`). A nested function never shares its name (N7), so no overload choice is involved.

### Tests

**N36. Functions declared in a test.** A test's statements are the body of a function with no parameters and no result (12.1), the *test's function*. Which kind of function a declaration in a test makes is decided at the declaration, where its captures are known (N13, with the test's variables as the variables around it):

1. **In a block inside a test's statements** (a branch, a loop body, the body of another function declared in the test): a nested function of the test's function, in every respect (N1 to N35). New: today `func` in such a block is a syntax error.
2. **At the top of a test, capturing nothing**: a function of the test, exactly as today (12.4). It is seen in the test from its declaration on and in the tests nested after it, it may take over a module function's name there, and it is named `$__test_<prefix>_<name>`; 12.4's known bugs are unchanged.
3. **At the top of a test that holds no tests, capturing something** (N13 gives it captures: it names a variable of the test, or calls a function of this case declared before it): a nested function of the test's function, in every respect. N5 to N10 apply: it is seen from its declaration to the end of the test's block, it takes no module name (`'helper' is already declared: a function that uses its test's variables cannot reuse the name of a function of the module`, N7's messages with "a function that uses its test's variables" for "a nested function"), and its name is its own in the test's function (N8). It is never registered in module scope, so it never reaches another test, in the checker or in the codegen (no `nameMap` entry): 12.4's known bugs do not apply to it. Its WAT name is the test's function's, a `.` and its name (`$test_counts.see`), placed after the test's function (N20). This fixes today's crash: a function at the top of a test that reads a test's `let` passes the checker and stops the compiler (`Unknown identifier 'x'` in codegen; probe `probes/t1.ents`).
4. **At the top of a group** (a test that holds tests, 12.3), naming a variable of the group: an error at each such name, since a group's statements are never run and the function could be called only in them: `'base' is a variable of the group "rectangles", whose statements are never run (12.3): a function declared at its top cannot use it`. The function is then case 2 (its captures are taken as empty), so its calls in the nested tests say nothing more.

A group's variables are not seen in the tests nested in it either. A nested test is a function of its own, and the group's `let` never runs. A use there is `'base' is a variable of the group "rectangles", whose statements are never run (12.3): a test nested in it cannot use it`. Today such a read passes the checker and stops the compiler (`Unknown identifier 'base'` in codegen; the simplicity critique's probe `grpvar.ents`, not kept here), a pre-existing bug (section 11) that the same cut fixes: the scope of a nested test reaches the group's declarations (`def`, `data`, functions, imports, 12.4), not its variables.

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
test "group" {
  let base: u32 = 1
  func plus(x: u32) -> u32 => x + base
  test "inner" {
    assert plus(1) == 2
    assert base == 1
  }
}
```

```errors
a function declared at its top cannot use it
a test nested in it cannot use it
```

(`plus` is then case 2: it captures nothing, and `plus(1)` in "inner" checks; the test build is not reached.)

**N37. Functions declared in a test are comptime arguments too.** 8.6's refusal of a function a test declares (`argument 1 of 'twice' must be a function declared at module level: 'helper' is declared inside a test`) is removed, with its message:

- a nested function of a test's function (cases 1 and 3 of N36) is given as any nested function (N29 to N31): `$sort<i32|test_by_distance.closer>`;
- a function of a test (case 2) is given by its WAT name, which is also its name in the instance's key: `$sort<i32|__test_by_distance_desc>`, labelled `sort(T = i32, before = desc)`. The instance calls that WAT name directly, as the test's calls do (it takes the name the checker gives it, `bindComptimeFuncs`, never a lookup of `desc` in the instance, where a test's names are hidden).

The instance exists only in the test build, as every instance that only tests ask for does (a build without tests does not check them). This removes the reason for the refusal, which was that the instance, a module function, could not name a test's function (the comment above `ofTest` in checker.ts).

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

data nums = mut [5:i32, -1, 8, 3]

test "a test sorts with a comparator that captures" {
  let center: i32 = 4
  func closer(a: i32, b: i32) -> bool => abs(a - center) < abs(b - center)
  func desc(a: i32, b: i32) -> bool => a > b
  nums.sort(closer)
  assert nums[0] == 5 && nums[1] == 3 && nums[2] == 8 && nums[3] == -1
  nums.sort(desc)
  assert nums[0] == 8 && nums[3] == -1
}
```

### Exports, values

**N38. Not exported.** A nested function is never exported, and its wasm function is not an export of the module. `export` before a `func` in a body is a syntax error (section 6). A nested function of an exported function changes nothing of the export.

**N39. Not a value.** A nested function's name may stand only as the callee of a call (`f(a)`), as the method of a method call (`x.f(a)`), or as the argument of a comptime function parameter. Anywhere else it is an error, whatever the context: `let g = f`, `apply(f, x)` with a parameter that is not `comptime`, `return f`, `f == g`, `f as u32`, a struct field `(cb: f)`, an array element, an `if` branch, `defer f`:

```ents
func apply(f: (u32) -> u32, x: u32) -> u32 => x

func f(x: u32) -> u32 {
  func inc(y: u32) -> u32 => y + 1
  let g = inc
  return apply(inc, x)
}
```

```errors
'inc' is a nested function: it can only be called, or given for a comptime function parameter
'inc' is a nested function: it can only be called, or given for a comptime function parameter
```

The expression is then given the recovery type, so its uses say nothing more. This refuses #59's case (a function value that passes the checker and emits invalid wasm, `(ref.func ...)` for a non-comptime parameter, probe `probes/t6.ents`) for nested functions only; module functions keep #59's behaviour, which this design does not fix.

### Limits

**N40. Registers.** 2.12's limits count a nested function's wasm signature: its own parameters and the registers of its captures are at most 1000, its own results and the registers of its writes at most 1000. The messages are 2.12's with the captures named: `the parameters are 1001 registers with the variables 'f' captures, more than the 1000 a wasm function takes — pass a large value by pointer`, and `the results are 1001 registers with the variables 'f' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer`, reported at the nested function's name when it is declared (its captures are known there, N13), so in source order with the body's other errors. An instance threading captures is held to the same, the message at the call that made it, followed by `, in sort(T = ..., before = ...)` as instance errors are. For the 50000-register count of a function (2.12), a call of a function with captures counts the registers of the captures it passes, as reading those variables would; the write-back is a write and is not counted. Each nested function is a function of its own for that count, as a test and an instance are.

**N41. Recursion.** A recursive nested function is a plain wasm call on the engine's stack: a recursion too deep traps (3.4). The compiler's own work is bounded: nesting by the parser's limit (N2), capture sets by the variables in scope, each computed once at its declaration (N13), instances by 8.4's limits (N33).

### The editor

**N42. Editor metadata (meta.ts, queries.ts).** A nested function is a name of its own, defined at its name, as a parameter or a local is (`recordDefinition` into `localDefs`, its uses through `recordReference`):

- **definition** from a call, a method call or a comptime argument goes to the nested function's name; from a use of a captured variable inside it, to that variable's declaration in the function around it.
- **references** of a nested function: its name, every call and method call, every comptime argument giving it; in a generic's body, per instance as for calls today (8.4, "In the editor"). The references of a captured variable include its uses inside nested functions.
- **rename** renames all of those; renaming a captured variable renames its uses inside nested functions.
- **hover** on a nested function's name or call: `func closer: func(a: i32, b: i32) -> bool — nested in by_distance; captures center, compared (writes compared)`. `HoverResult` gains `captures?: string` (`center, compared (writes compared)`), `hoverText` prints `captures ...` after `nested in ...`; `--json` gives the field. No captures: no `captures` part. On a use of a captured variable inside a nested function: the variable's hover plus `captured from by_distance`. A comptime function parameter given a nested function shows it as today: `before: (T, T) -> bool — in sort(T = i32, before = by_distance.closer): by_distance.closer(a: i32, b: i32) -> bool`.
- **document symbols**: each nested function is listed after its enclosing function (pre-order), `kind: 'func'`, `name` its path (`by_distance.closer`), `offset` and `length` of its own name, `type` its own signature. Today's list has no test functions; nested functions of tests are not listed either.
- **meta** (`buildMeta`): a `MetaSymbol` of kind `func` for each nested function, `def` at its name, `refs` at its uses; hints at its calls carry its signature as for any call; in a generic's body, per-instance hints as for calls. `collectFuncBody`, `generateHintsForBlock` and the test walkers descend into `FuncDecl` statements.
- **warnings**: `'f' is never used` for a nested function nothing calls or gives (N20), `'max' replaces the builtin max in the body of 'f'` (N7).

A generic that nothing instantiates has no instance to go by (8.4): its nested functions are found by syntax in its body, as its parameters are.

---

## 6. Errors and messages

### Check errors (new)

| Case | Message | At |
|---|---|---|
| Nested function without a name | `a function declared in a function body needs a name: func name(x: T) -> R => ...` | the `func` |
| With comptime parameters | `a generic function is declared at module level, not inside a function` | the `func` |
| Generic type | `a generic type is declared at module level, not inside a function` | the `func` |
| Name of a module declaration | `'g' is already declared: a nested function cannot reuse the name of a function of the module` (`a generic function`, `a global`, `a def`, `a data block`, `an import`) | its name |
| Name of a variable or nested function seen | `'g' is already declared: a nested function cannot reuse the name of a parameter` (`a named result`, `a variable in scope`, `a loop variable in scope`, `an if let binding in scope`, `a comptime value parameter`, `a nested function in scope`) | its name |
| A nested function's name and another name of the same function (N8) | `'g' is already declared in 'f': a nested function's name is its own in the whole function that declares it` | the later of the two declarations |
| Its parameter or result hides an enclosing variable | `'x' is already declared: a parameter of a nested function cannot reuse the name of a parameter` (`a result of a nested function`; the kinds as above) | the parameter |
| Call before the declaration | `'g' is used before its declaration: a nested function is seen from its declaration to the end of its block` | the name |
| Call after its block | `'g' is seen only in the block it is declared in` | the name |
| Variable declared after the nested function | `'v' is declared after 'g': a nested function uses only the variables declared before it` | the name |
| Used as a value | `'g' is a nested function: it can only be called, or given for a comptime function parameter` | the name |
| `break` / `continue` out of it | `cannot break out of a nested function` / `cannot continue out of a nested function` | the statement |
| A capturing function at the top of a leaf test takes a module name | `'g' is already declared: a function that uses its test's variables cannot reuse the name of a function of the module` (the kinds of N7) | its name |
| A function at the top of a group names a group's variable | `'v' is a variable of the group "t", whose statements are never run (12.3): a function declared at its top cannot use it` | the name |
| A test nested in a group names a group's variable | `'v' is a variable of the group "t", whose statements are never run (12.3): a test nested in it cannot use it` | the name |
| Parameters over 1000 registers | `the parameters are 1001 registers with the variables 'g' captures, more than the 1000 a wasm function takes — pass a large value by pointer` | its name |
| Results over 1000 registers | `the results are 1001 registers with the variables 'g' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer` | its name |

Warnings: `'g' is never used`; `'max' replaces the builtin max in the body of 'f'`.

Removed: 8.6's `argument 1 of 'twice' must be a function declared at module level: 'helper' is declared inside a test` (N37).

Order: a nested function's signature and body are checked where it stands, with the body of the function that declares it (pass 5 of "About This Reference"), so its errors come among that body's, in source order. Its capture sets are computed at its declaration (N13), so the two register-limit errors are reported there too, in source order, with nothing to sort into place.

### Parse errors for unsupported function syntax

Today a lambda gets ohm's list of 35 to 60 expected tokens (probes `t3`, `t4`, `t2`). `parser.ts`'s `extractError` rewrites the message of the first syntax error when one of these holds at its position `pos` (the rightmost failure). The `Line L, col C:` header, the source lines and the caret stay; the `Expected ...` line is replaced by the sentence. The rules are on tokens, stated so that another parser can apply them:

| # | Where the first syntax error is | Message |
|---|---|---|
| P1 | where `"=>"` is not among the expected tokens, either at `\|\|`, or at a `\|` that begins, on its line, a parameter list closed by `\|`: one or more names, each with an optional `: Type`, separated by commas (the regular expression below). So `xs.any(\|x\| x > n)`, `\|a, b\| a < b`, `\|x: u32\| ...`, `\|\| true`; not the typo `a \| \| b` (no name and closing `\|` after the second `\|`), and not a match arm `1 \| 2 => ...` or `a \| b => ...`, which expect `"=>"` and keep ohm's message | `there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name` |
| P2 | at `=>`, right after `)` or after a name, whitespace between allowed (`(x) => x + 1`, `(a, b) => a < b`, `(x: u32) => ...`, `x => ...`, `fn(x) => ...`) | the same as P1 |
| P3 | at a `>` right after a `-` (the `>` of `->`: a valid program has `->` only in types, so a failure there was reading `-` as a minus; `let g = (x: u32) -> u32 => x + n`) | the same as P1 |
| P4 | the identifier `fn` (the whole word) stands before `pos` on the same line, as the first token of a statement or a module item (the first token of its line, or right after `{` or `;`) or right after `(` or `,`, and is followed by `(` or by whitespace, a name and `(`: `fn twice(x: u32) -> u32 { ... }`, `xs.any(fn(x) { x > n })`. Not `=> fn(x) + )` (a call of a function named `fn`, which is a legal name, 1.4, after `=>`) | `a function is declared with func: func name(x: T) -> R { ... }` |
| P5 | at the keyword `func` (`xs.any(func(x: u32) -> bool => x > n)`, `let g = func(...)`, an arrow body `=> func ...`; with N1, a `func` that starts a statement or a declaration parses, so a failure at `func` is one where an expression was wanted) | `a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name` |
| P6 | at the keyword `export`, where `"}"` is among the expected tokens: ohm expects a `}` at an `export` inside a function body or a test (the simplicity critique's probes `p6.ents` and `p6t.ents`, not kept here), and not at module level (`p6b.ents`, `export export func`), so no brace counting is needed | `export is written at module level: a function declared in a body cannot be exported` |

P1's parameter list, as a regular expression matched on the source text from `pos` (JavaScript syntax; `\|` is a literal bar):

```
^\|\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?(\s*,\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?)*\s*\|
```

They are tried in the order P4, P1, P2, P3, P5, P6 (P4 first: `fn g(x: u32) -> u32` fails at the `>` of P3). Positions measured with today's parser (probes in `probes/`): `|x|` fails at the `|`; `(x) =>`, `x =>`, `(x: u32) =>` and `fn(x) =>` at the `=>`; `func(...)` in an argument at `func`; `fn(x) {` at the `{`; `(x: u32) -> u32` and `fn g(x: u32) -> u32` at the `>` of `->`. None of these positions is reached by a program that parses today, and a failure there that is not a lambda (a match arm outside a `match`, `x => 1`) is rare and still gets a message that says what is written instead. Each rule is tied to the shape of the text at or before `pos`; every other syntax error keeps ohm's message (`Expected ...`), and the reference says so (section 7, edit 15). The spec examples pin only the canonical forms (E18): `|x| ...`, `(x) => ...`, `fn twice(...)` as a statement, `func(...)` as an argument and `export` in a body. The parser unit tests pin the near shapes that keep ohm's message: a call of a function named `fn` on a broken line (`fnmisfire.ents`), the typo `a | | b` (`pipe.ents`), and a match arm `1 | 2 => ...` and `a | b => ...` in a `match` (where `"=>"` is expected). Nothing changes for programs that parse: no grammar rule is added for these. (A grammar near miss for `(x) => e` is not possible: `if (c) => 1 else => 2` is valid today, and an ordered-choice alternative for it in `PrimaryExpr` would take `(c) => 1` as a lambda and break that `if`.)

---

## 7. Reference and grammar edits

### docs/encantis.md

1. **3.4 Functions, new subsection `#### Nested Functions`**, after `#### Calling Conventions` and before `#### Function Types and Pointers`. Draft text in section 7.1 below; its examples are spec examples (`<!-- spec:begin compile -->` regions).
2. **Chapter 3 intro.** The table row "A function body | statements only: ..." gets ", and functions (a nested function, [Nested Functions](#nested-functions))". The sentence "Anything else is a syntax error at its keyword: a `def`, `data`, `global`, `type` or `func` in a function body, ..." drops `or func` (and says "`export` before a `func` in a body is a syntax error too"). The **Names** paragraph adds: "A nested function's name is its own where it is seen: it takes no name of the module, of a variable or of another nested function seen there ([Nested Functions](#nested-functions))."
3. **3.3 Variables**, the paragraph "Its name is its own: it can't be the name of a parameter, a named result or another variable seen there, nor of a global, `def`, `data` block, function or import of the module": add "nor of a nested function of its function, declared before or after it ([Nested Functions](#nested-functions))". And one sentence: "A nested function reads and assigns the variables of the function around it that are seen where it is declared ([Nested Functions](#nested-functions))."
4. **3.4 "A function has a name"** paragraph: add that a nested function needs one too (N4).
5. **3.4 Function Types and Pointers**, the "Not implemented: function values at run time" box: add "A nested function is never a value: `'inc' is a nested function: it can only be called, or given for a comptime function parameter`."
6. **2.2 Ranged Integers, Narrowing**, the paragraph "Nor does a comparison narrow a variable that is assigned anywhere in the region it covers ...": define the region as N18 does (the code narrowed together with every condition the bounds come from: for an `elif` or `else`, the earlier conditions of the chain too; for a guard or `... when c`, `c` and the rest of the block), say that `set (a, b) = ...` assigns `a` and `b`, that naming a nested function that writes a variable assigns it ([Nested Functions](#nested-functions)), and that a comparison narrows a variable inside a nested function declared in the code it narrows. Add N18's `at`, `at_and` and `at_guard` example to the errors block there, and its `total`/`at` example with its test (E8b), or link to them in the new subsection.
7. **4 Evaluation Order**: two sentences. "The object of an index or a range is evaluated before the index and the bounds, also in `xs[i] ?? d`, `if let v = xs[i]` and `&xs[i]`." And "A nested function's captured variables are read after its arguments, and those it assigns are assigned back before the expression goes on ([Nested Functions](#nested-functions))."
8. **4.9 Method-Call Syntax**, rule 5: "A nested function is called this way too."
9. **5 statements table**: a row `func` | declares a nested function | [3.4](#nested-functions).
10. **5.2 Loop Variables**: the list of names a loop variable cannot take adds "a nested function of its function, declared before or after the loop"; the errors block gains `'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it`. The sentence about assigning a loop's variables: "also from a nested function the body calls".
11. **4.7 `if let` bindings**: the same addition to the names a binding cannot take.
12. **5.3 `return`, `break` and `continue`, Defer**: one sentence each: `return` in a nested function leaves it only; `break`/`continue` cannot leave a nested function (`cannot break out of a nested function`); a `defer` in a nested function belongs to it, and the variables it writes are given back after its deferred expressions run.
13. **8.4 Instances**, Identity: "A nested function given for a comptime function parameter is a function like any other: two instances are one when they are given the same nested function." Place and names: `$sort<i32|by_distance.closer>`.
14. **8.6 Comptime Function Parameters**, "Giving one": add the bullet "the name of a nested function seen at the call ([Nested Functions](#nested-functions)), also one that uses the variables of the function around it: the instance then takes those variables as extra parameters, and gives back the ones assigned, as the nested function does (N30)". "Nothing else is a function there" drops "not a function a `test` declares", and the sentence and message about test functions after the errors block go (N37): a function a test declares can be given, and its instance exists only in the test build. Add the `by_distance` example (N29) with its test, and E25, `each_twice`: a nested function in a generic's body that calls the comptime parameter takes the captures of the function given for it.
15. **8.9 Not Implemented**, the row "An expression or a function written in place (a closure) for a comptime function parameter": split into "A function written in place, `sort(xs, |a, b| a < b)` | a syntax error: `there are no lambdas: declare a nested function, ...`" and "An expression for a comptime function parameter | `argument 3 of 'sort' must be the name of a function: before is a comptime function parameter`". In the new subsection, after the syntax-error examples: "These messages are given for the forms shown; any other syntax error keeps the parser's list of what it expected."
16. **12.3 Groups and 12.4 Declarations in a Test**: in 12.3, after "Statements written in a group, beside its tests, are checked but never run": "so the tests nested in a group cannot use its variables, and a function declared at its top cannot either (`'base' is a variable of the group "rectangles", whose statements are never run (12.3): ...`)". In 12.4, the bullet on functions gains: "A function declared at the top of a test that uses the test's variables is a nested function of the test ([Nested Functions](#nested-functions)): it is seen in that test alone, from its declaration on, and it takes no name of the module. A function declared in a block of a test is a nested function too." Add N36's `see` example and its errors block, and N37's sorting test. The known bugs of 12.4 stay as they are for the functions that capture nothing.
17. **15.5 Closures**: retitle the body (keep the heading, so the anchor stays): first paragraph "**Implemented: functions that capture without escaping.** A function declared in a body captures the variables of the function around it ([Nested Functions](#nested-functions)), with no memory, table or environment: it never outlives that function, since it is never a value." Then "**Not implemented:** closures that escape: a function value that holds captured variables, stored, returned or passed at run time (#167)", the `make_counter` example kept as the design example of that, the "possible implementation" and "design questions" kept for escaping closures, and the lambda question answered: "Encantis has no lambda syntax; a nested function is declared with `func` and passed by name."
18. **Implementation Status**: the row "SIMD (`v128`), ..., closures | Not parsed: a syntax error" becomes "..., closures that escape their function" (and the lambda message: "a lambda is a syntax error that says to write a nested function"). No new row: nested functions are implemented.
19. **About This Reference**, the passes list: in pass 3 ("every other declaration ... functions' parameter and result types") add "(of module functions; a nested function's are checked with the body that declares it, pass 5)".
20. **Tools**: the `hover` command's output gains the `captures` part (N42).
21. **8.8 Generics Across Modules**, where it says how a call in an instance's body is resolved: "A lookup in a generic's body never finds a nested function of the call site (of a function that asked for the instance); it reaches the instance only as a comptime argument. Nested functions declared in the generic's own body are found there as in any body (N32, N34)."

### 7.1 Draft of the new subsection

The implementer should paste this into 3.4 and keep it in the reference's style; the examples are complete modules and run under `bun test spec`.

````md
#### Nested Functions

A function can be declared inside a function body, as a statement: a *nested function*. It is written as any function is, with a block or an arrow body, and it reads and assigns the variables of the function around it. It is called only where its name is seen, and it is never a value: nothing stores it, returns it or passes it at run time. It can be given for a comptime function parameter ([8.6](#86-comptime-function-parameters)). In WebAssembly it is a function of the module that takes the variables it uses as extra parameters and gives back the ones it assigns as extra results; every call of it is a direct `call`.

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
  assert count_over([1, 5, 2, 7], 2) == 2
  assert count_over([9], 10) == 0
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

func note(x: u32, limit: u32, n: u32) -> (n: u32) {
  if x > limit { n += 1 }
}

test "a nested function reads and writes its function's variables" {
  assert count_over([1, 5, 2, 7], 2) == 2
  assert count_over([9], 10) == 0
}
```

<!-- spec:end -->

**Where one stands.** `func` is a statement in any block of a body: the function's body, a branch, a loop body, a match arm, and the body of another nested function, to any depth. A function declared in a loop body is one function, as a `let` there is one variable. An arrow body holds no statement, so no function. A nested function has every form a function has (a block or arrow body, named results, `inline`), and needs a name; it cannot be generic, and it cannot be exported:

[E16, inside `<!-- spec:begin -->` / `<!-- spec:end -->`:]

```ents
func f(n: u32) -> u32 {
  func(x: u32) -> u32 => x + 1
  func pick(comptime T: type, a: T) -> T => a
  func Box(comptime T: type) -> type => (v: T)
  for i in n {
    func stop() { break }
  }
  return 0
}
```

```errors
a function declared in a function body needs a name
a generic function is declared at module level, not inside a function
a generic type is declared at module level, not inside a function
cannot break out of a nested function
```

**Where it is seen.** From its declaration, itself included, to the end of the block it is declared in, with the blocks inside that block. So it calls itself, and the nested functions declared before it, but not one declared after it: two nested functions do not call each other (declare those at module level). After its block its name is not seen. A `let` is different: it is seen to the end of its function ([3.3](#33-variables)), since it is a variable, which holds a value after its block. But a nested function's name is its own in the whole function that declares it, as a `let`'s is: no variable of that function and no other nested function of it, declared before or after it, in its block or another, has that name.

[E12: the `twice` / `half` example and errors block of N5.]

**Its name** is new where it is declared: not the name of a function, global, `def`, `data` block or import of the module, nor of a variable or nested function seen there; and, in its own function, nothing else takes it, a loop variable included (`'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it`). A builtin's name replaces the builtin where the function is seen, with a warning ([10](#10-builtin-functions)). Its own parameters, results and variables take no name of a variable it could use (below), so in its body every name means one thing; they can have the name of a global, a function, an import or a `data` block of the module, which they hide there, as a module function's parameters can.

[E13 and E14: the examples and errors blocks of N7 (`total`, `size`, `n`, `keep`), N8 (`for step in 3`, `let tick`) and N9 (`g(x: u32)`), and E15, N11's `early`/`late`.]

**What it uses.** A nested function sees what the function around it sees where the nested function is declared: the names of the module, the parameters and named results, the `let`s declared before it, and the variables of the loops, `if let`s and match arms around it. A variable declared after it is not seen in it, even where it is called after that variable (`'late' is declared after 'early': ...`). Globals, `def`s and `data` are the module's, and it uses them as any function does. Its *captures* are the variables seen where it is declared that its body names (the bodies of the functions declared in it included), together with the captures of the nested functions seen there that it calls or gives, and, in a generic, of the functions given for the comptime function parameters it calls; it *writes* those it assigns, the same way. An assignment through registers (`p.x = 1`, `b.arr[1] = 9`) assigns the variable; one through a pointer or a slice (`q.x = 1` with `q: *mut Point`, `s[i] = 1`) writes memory, and only uses it. All this is known where the function is declared, from the names in its body.

**The variables are shared.** A nested function reads a captured variable as it is when it reads it, and what it assigns is the variable's value from then on, in the function around it too: by reference, as if its body stood where it is called. The order is exact: a call's receiver and arguments are evaluated left to right, then its captures are read, then it is called, and the variables it writes are assigned before the expression goes on. So `n + bump()` reads `n` before `bump` changes it, and `bump() + n` after; `n += bump()` is `n = n + bump()`, which reads `n` first ([4.5](#45-assignment-and-compound-assignment)). In `rest[drop_one()] ?? 99`, `rest` is read before `drop_one` runs ([Evaluation Order](#evaluation-order)).

[E4: N16's `order`, `lost` and `kept` with their test; E5: N13's `tally` with a test `assert tally([1, 2, 3]) == 12`; E6: N17's `thirds`, `scaled`, `walk` and `poked` with their test; E23: N16's `first_of_old` with its test. All in one `<!-- spec:begin compile -->` region.]

A variable it assigns counts as assigned wherever the function is named: a comparison does not narrow the variable where the code it narrows, or the condition it comes from, calls or gives the function ([Ranged Integers](#ranged-integers)). In `if i < 4 && far()`, `far` runs after the comparison. A call of a function does not assign that function's own variables, so a recursive call leaves the caller's parameters narrowed. A comparison around a nested function's declaration narrows the variables in its body, since it runs only there. A loop count it assigns is still read once, before the loop.

[E8: N18's `at`, `at_and` and `at_guard` and their errors block; E8b: N18's `total` and `at` with their test, and the refused `at` with `far` declared in the region; E7: N19's `passes` and its test.]

**In WebAssembly.** A nested function is a function of the module. The nested functions of a function follow it, in source order, each followed by its own nested functions: for `a` declaring `b` and then `d`, and `b` declaring `c`, the order is `a`, `b`, `c`, `d`. Its parameters are its own and then, for each variable it captures, the variable's registers (a struct one for each field, a slice its pointer and length), in the order the functions around it declare those variables, the outermost function's first; in an instance of a generic, the variables it reaches through a comptime function parameter come after those, in the order of the instance's own extra parameters ([8.6](#86-comptime-function-parameters)). Its results are its own and then the registers of the variables it writes, in the same order. A call passes the variables after the arguments and assigns those written back from the results, last first. Where the call stands in the middle of an expression, that sequence is a `block` whose value is the call's own results. A nested function that captures nothing is exactly the function written at module level.

[N23's `wat` block for `order`; E3: N28's `climbs` with its `same-wasm` twin; E2: N24's `area` with its `same-wasm` twin; E21: N20's `a`/`b`/`c`/`d` with its `same-wasm` twin. The prose after the WAT: "`$order.bump` gives back `n` after its own result; the call in `show(bump())` is a `block` because its value is used."]

**What it cannot do.** `return` leaves the nested function, not the function around it, and runs its own deferred expressions; the variables it writes are given back after those run, at every exit, and its own results are given as a module function gives them (at the end of its body, after its deferred expressions). `break` and `continue` cannot leave it (`cannot break out of a nested function`). A nested function is not a value (`'inc' is a nested function: it can only be called, or given for a comptime function parameter`), so it is never stored, returned, compared or passed at run time, and it cannot outlive its function. There is no lambda: `xs.any(|x| x > n)` is a syntax error that says to declare a nested function.

[E17: N39's `inc` example and errors block; E9: N27's `later` with its test; E24: N25's `outer` with its test; E18: one block per syntax error, each followed by its errors block with the message's first words:

- `func f(xs: []u32, n: u32) -> u32 => xs.count(|x| x > n)` → `there are no lambdas`
- `func f(xs: []u32, n: u32) -> u32 => xs.count((x) => x > n)` → `there are no lambdas`
- `func f(n: u32) -> u32 {` / `  fn twice(x: u32) -> u32 { x * 2 }` / `  return twice(n)` / `}` → `a function is declared with func`
- `func f(xs: []u32, n: u32) -> u32 => xs.count(func(x: u32) -> bool => x > n)` → `a function is not a value`
- `func f(n: u32) -> u32 {` / `  export func twice(x: u32) -> u32 => x * 2` / `  return twice(n)` / `}` → `export is written at module level`

(`count` need not exist: a syntax error stops the file before any name is looked up.) After them: "These messages are given for the forms shown; any other syntax error keeps the parser's list of what it expected."]

A function declared in a `test`'s block, and one at the top of a test that uses the test's variables, is a nested function of the test ([Declarations in a Test](#124-declarations-in-a-test)). A nested function given for a comptime function parameter takes its captures into the instance ([8.6](#86-comptime-function-parameters)). In a generic, each instance has its own nested functions ([8.4](#84-instances)).
````

The "What it cannot do" paragraph also takes N27's `later` example (a deferred call in a nested function whose write reaches the function around it), as a spec example with its test.

### docs/grammar.md

- `## Statements`: `Statement = FuncDecl | LetStmt | SetStmt | ...` with a sentence: "A `func` in a body declares a nested function (reference 3.4); it has the module rule's forms, and the checker refuses the generic ones there."
- `### Functions`: the sentence "There is no lambda: a function is declared at module level (or in a test)." becomes "There is no lambda: a function is declared at module level, in a test, or as a statement in a body (a nested function, reference 3.4)."
- The intro sentence "Statements stand only in function bodies and tests." stays.

### Other files

- `docs/agent-guide.md`: one line in its list of language facts: nested functions exist, capture by sharing, and replace both lifted helpers with context structs and lambdas (`func keep(x: u32) -> bool => x > n` then `xs.count_if(keep)`).
- `spec/README.md`: nothing.

---

## 8. Test plan

### 8.1 Spec examples (the conformance suite)

All in the new subsection unless said, each a whole module, in compile regions so that their tests run:

| # | Example | Pins |
|---|---|---|
| E1 | `count_over` + same-wasm twin | N1, N13, N21 to N23 statement form, zero cost with captures |
| E2 | `area` with `w.double()` + same-wasm twin | N24, N35 |
| E3 | `climbs` + same-wasm twin | recursion, captured named results, `return` with captures (N25), write-back order |
| E4 | `order`, `lost`, `kept` | N14, N16 (by reference = copy-in/copy-out), value-position block |
| E5 | `tally` | N13 transitive captures, nested calling nested |
| E6 | `thirds`, `scaled`, `walk`, `poked` | N17: loop variable assigned, if-let binding, struct parts, writes through register paths (`b.arr[1]`, `a[1][0]`) |
| E7 | `passes` | N19 count read once |
| E8 | `at`, `at_and`, `at_guard` (errors) | N18 narrowing: through a call, through a later operand of the condition, through a guard's condition |
| E8b | `total` and `at` with `get` (pass), and `at` with `far` declared in the region (errors) | N18: a recursive call does not assign the caller's variables; narrowing reaches into a nested body, and is refused when the region declares a function that assigns |
| E9 | `later` | N27 defer in a nested function |
| E10 | `by_distance` (in 8.6) | N29, N30 threading, method form of a comptime argument |
| E25 | `each_twice` and `total_twice` (in 8.6) | N13: a call of a comptime function parameter counts as a call of the function given for it |
| E11 | `over` + `count_if` (in 8.4 or the new subsection) | N34, N31 per-instance nested functions |
| E12 | N5 errors (`twice`, `half`) | scope messages |
| E13 | N7 errors (names) | name messages |
| E14 | N8 (`for step in 3`) and N9 (`g(x)`) errors | no hiding |
| E15 | N11 (`early`/`late`) | declared-after message |
| E16 | N4 + N26 errors | unnamed, generic, generic type, break |
| E17 | N39 errors | value use, twice |
| E18 | P1, P2, P4, P5, P6 syntax errors, one block each | parse messages |
| E19 | N36 (`see`), and the `group` example with its errors block (a group's function and a nested test naming the group's `let`), in 12.4 and 12.3 | tests |
| E20 | N37's sorting test (`closer` captures, `desc` does not), in 12.4 | functions declared in a test given for a comptime function parameter |
| E21 | N20's `a`/`b`/`c`/`d` + same-wasm twin | pre-order placement at depth two |
| E23 | N16's `first_of_old` | the object of a checked index is read before the index |
| E24 | N25's `outer` | end of a nested body: deferred expressions, then named results, then captures |

Each errors line is the part of the message after `already declared:` where there is one (another workflow is changing what comes before it).

### 8.2 Same-wasm blocks

E1, E2, E3 and E21 above. They compare the module built without tests; their test blocks are identical anyway. They pin, for the Rust rewrite: function placement right after the enclosing function, parameter and result order, statement-position calls without a block, epilogue order (own results then captures). No same-wasm block uses a value-position call with written captures: its hand-written equivalent needs a temporary `let`, which is one more local, so the bytes differ (the nested form is the smaller one).

### 8.3 Unit tests

- `parser.test.ts`: `func` in every block kind parses to a `FuncDecl` statement; `inline func` in a body; the typeFunc alternative in a body; each P1 to P6 message and its position; the near shapes that keep ohm's message (a call of a function named `fn` on a broken line, `fnmisfire.ents`; `a | | b`, `pipe.ents`; match arms `1 | 2 =>` and `a | b =>`; `export export` at module level, `p6b.ents`); a program with `if (c) => 1 else => 2` still parses; `return` on a line before `func` is a bare return.
- `checker.test.ts`: every message of section 6, with positions; captures and writes (N13) for: direct read, direct write, `set (a, b)`, `x.f = v`, `b.arr[1] = 9` and `a[1][0] = 7` (writes), `s.p.x = v` with a pointer field `p` and `q.x = v` with `q: *mut T` (uses only), value-array element write, write through a slice (not a write), shorthand argument `(x:)`, a label `(a: v)` (names `v` only), a nested function calling a sibling, a grandchild calling its grandparent's sibling, self-recursion, a child calling its parent (the parent's sets computed at its declaration), a variable named only in an uncalled nested function (counted, N13), a comptime function parameter called in a nested function of an instance (the given function's sets), an instance given two capturing functions with an overlapping variable; the structural order (N13, N30) across nesting levels and with hidden captures; N8 in both directions (a loop variable or `let` after, a nested function after a loop variable), and a parameter of another nested function named like it (N9); narrowing refused through a call, through a call of a call, through a comptime argument, through a later operand of the condition (`if i < 4 && far()`), through a guard's condition, through an earlier condition for an `elif` and an `else`, through `return when` with a call in `c`; allowed where the nested function only reads, in a recursive nested function whose own parameter is assigned elsewhere in its body, and inside a nested function declared in the narrowed code; the regressions without nested functions: `set (i, j)` and the three `if`-in-a-condition forms of the soundness critique's `n1.ents` (refused now); the tests: N36's four cases, a capturing test item named like a module function, a group's variable named in a nested test, N37 with both kinds of test function; the 1000-register limits with captures (a captured `[1000]u8`), reported at the declaration; the warnings.
- `codegen.test.ts`: the WAT of N21 to N25 for each exit kind (`return v`, bare return with named results, end of block with a `defer` that assigns a named result and a capture, arrow body, `return` inside a loop, `defer` with `return`); value-position block vs statement form; struct and slice captures; a capturing call as a builtin operand (`max(n, bump())`: `useTwice` must not re-read `n`); as the value of an assignment whose target's address reads a written capture (`buf[i] = setter()` with `setter` writing `i`: the address uses the old `i`); a captured count in a `for` (not steady); the object-first order of N16 for `xs[f()] ?? d`, `if let v = xs[f()]`, an optional `&xs[f()]` and `xs[a..f()]` with `f` writing `xs`, and the unchanged instructions where (a) or (b) of N16 holds; output order of nested functions (pre-order, three levels); a nested function in a test, in a capturing test item (placed after the test's function, no `nameMap` entry), in an instance; the parameter order of a nested function of an instance with own and hidden captures; validation of every module with wabt.
- `generics.test.ts`: N30 to N34: instance signature with hidden captures and writes; the hidden-capture order with two comptime function parameters given overlapping captures (parameter order, first occurrence kept); a parameter passed on to a second generic; a generic recursing with the parameter; a nested function in a generic body calling the comptime parameter, with an own capture and a hidden one, given to a second generic (the `count_seen` case: both signatures), with the generic declared above and below its caller (same bytes); two calls sharing an instance; two nested functions making two instances; instance names and labels; 8.4's limit with a nested function made in each instance; a test's function (N37) given in a test.
- `loader.test.ts`: a nested function given to a generic of another source module (N33): checks, compiles, runs; and the `count_seen` case with `count_seen` in the other module: the signatures are those of the same-file case.
- `meta.test.ts` / `queries.test.ts`: definition, references, rename, hover (with and without captures, on a captured variable's use inside), document symbols (pre-order, path names), per-instance hover in a generic, `'f' is never used`.
- `golden.test.ts`: unchanged; every example must compile to the same bytes. Nothing in today's programs declares a nested function. The changes that reach programs without one are the narrowing fixes (refusals only, of programs that assign a narrowed variable in a `set` pattern or in a condition) and the object-first order, whose WAT is unchanged under N16's conditions (a) and (b); the two examples with a call in a checked index (`types/match-subject.ents`, `data/trie/trie.ents`) meet (a).

### 8.4 Differential probes

1. **Hand-lifted twins.** A test-only script (`packages/compiler/nested.test.ts` or a scratch tool) that, for a corpus of programs with nested functions, produces the hand-lifted program by source rewriting (lift each nested function to module level right after its outermost function, add its captures as parameters and its writes as named results named like those parameters, rewrite each statement-position call as `set (w1, ..., wk) = f(args, c1, ..., cn)` or `w = f(...)`), compiles both, and compares the `.wasm` bytes. The lifter must not use the compiler's capture analysis: it computes captures by its own walk, so the two implementations check each other. Covers E1/E3-like code at scale.
2. **By-reference oracle.** A generator of small random programs in a subset (u32 variables, lets, nested functions that read and write them, calls in expressions and arguments, `+=`, `if`, bounded loops and bounded recursion, `defer` of a nested call) that writes each program twice: as Encantis, and as JavaScript where nested functions are JS closures (which share by reference). Run the wasm and the JS on random inputs and compare results. This checks N14 to N16 and N27 (that copy-in/copy-out with the stated order is by-reference), including the cases `n + f()`, `f() + n`, `n += f()`, `g(f(), n)`, captures passed through two levels, and a deferred write. Arithmetic is kept mod 2^32 in the JS (`>>> 0`). The subset also has slice variables (two `data` arrays to point them at, a JS array in the twin): `xs[f()] ?? d`, `if let v = xs[f()]`, `&xs[f()]` read back through `.*`, and `xs[a..f()] ?? ys` with `.len`, where `f` assigns `xs`. These are the forms whose lowering N16 fixes; u32 variables alone would not find that bug.
3. **Board-builder rewrite.** Port a handful of the port's lifted helpers and loops-instead-of-lambdas back to nested functions (one context-struct function, one with module globals reset by hand, a `sort` with a capturing comparator, an `any`) and compare the port's oracle outputs before and after. This is the motivating case; it checks the ergonomics too.
4. **Mutation checks of the soundness rules**: break, one at a time, N18's part 2 (ignore named functions in narrowing), N18's conditions (leave them out of the region), N19 (ignore named functions in `mayChange`), and N16's object-first order (always keep today's instructions), and see that E7, E8, E23 and the unit tests fail.

### 8.5 Runs

`bun test spec`, the unit files, and the full `bun run ci` under the shared CI lock.

---

## 9. Implementation guide, file by file

**encantis-grammar.ohm / encantis-grammar.bundle.ts / encantis-actions.ts / ast.ts.** N1. Add `FuncDecl` to `Statement`; regenerate the bundle (`bun scripts/bundle-grammar.ts`); `Statement` and `Block` types accept `FuncDecl | TypeFuncDecl`; the visitor's `walkStatement` descends into a `FuncDecl` statement (its signature and body) so that walkers that look for reads in a body (`seenInItsBlock`) see the nested ones.

**parser.ts.** Section 6's P1 to P6 in `extractError`, from `pos` and the source text; keep `span` and `expected`; replace only the final `Expected ...` line of `message` and set `shortMessage` to the sentence.

**checker.ts.**

- `checkStmt` gains `case 'FuncDecl'` (and `'TypeFuncDecl'` for N4): `checkNestedFunc(decl)`:
  1. N4 refusals; in a test, the existing test refusals.
  2. Name checks: N7 through `takenName`, extended with `'a nested function in scope'` for a nested function symbol; N8 through the set of the declaring function's own names (its parameters, results, `let`s, loop, `if let` and match variables and nested functions, collected once per function by a walk that does not enter nested functions), and, at each later variable declaration of that function, the same set's nested-function names.
  3. Resolve the signature in the current scope (types, an instance's bound types), with N9 applied to its fields (`bindFields` gets a flag: a field whose name `lookup` finds as a variable or nested function of the functions around is an error).
  4. Compute the sets of N13 (seen, uses, assigns, calls, captures, writes, ordered) by one walk of the declaration's body, nested bodies included, resolving names against the current scope (`lookup`) and the comptime function parameters of the instance being checked; store them on the `NestedFunc` record. Then the N40 limits. In a test, classify the declaration (N36) from these sets.
  5. Declare the symbol, `{ kind: 'func', type, inline, nested: NestedFunc }`, in the scope of the block being checked. Blocks get a scope of their own, marked `bindings: true` so that `letScope()` passes through it and `let`s stay function-scoped (N10); only blocks that declare a nested function need one, but giving every block one is simpler and harmless. Record the definition (`recordDefinition`, into `localDefs`). Mark the declaration in `declared` so that a second check of the same statement (a look, a builtin operand checked again) declares nothing twice.
  6. Check the body as `checkFuncBody` does, with the current scope as parent, and with the function context saved and reset: `currentReturnType`, `resultsInOrder`, `namedTail`, `loopDepth = 0`, `deferLoopDepth = null`, a new `variables` map, and a "current nested function" marker for N26. The narrowing stack is kept as it is (N18, "Into a nested function's body"). Do not call `settleLiterals` at its end: the outermost function's does it (its pending literals belong to the same body). Run `seenInItsBlock` and `checkSize` for it as a function of its own.
- No recording of uses or call edges and no pass after the body: every set is computed at a declaration (step 4). The order of N13 needs, for each captured variable, the function of the chain that declares it and its place in that function's text: keep, per function being checked (module, test, instance or nested), the list of its variables in declaration order, filled as `bindFields`, `bindPattern`, `bindNamedPart`, `bindName` declare them (a variable seen at a nested declaration is always declared already). An instance's hidden captures (N30) are computed when it is asked for, from the given functions' stored sets. Expose in `TypeCheckResult`: `nested: Map<AST.FuncDecl, { watName, captures, writes, parent }>`, the instance hidden captures (by instance name), and for each call node of a capturing function the capture list it passes (the codegen needs, at the call, the registers of each captured variable: locals by name in a plain or nested function, the hidden-capture parameters by identity in an instance).
- `lookup` misses: the N5 and N11 messages, from a per-outermost-function index of nested function names and their blocks, and of variables with their declaration offsets.
- N39: in `inferExpr` for an `IdentExpr` that resolves to a nested function, outside the three allowed positions (call callee, method name, comptime argument): the error, recovery type. The positions are known where the call and the comptime argument are checked; the simplest is to check the callee and comptime-argument identifiers through a path that does not call the general `IdentExpr` inference.
- `evalComptimeArg`: a nested function symbol gives `{ kind: 'func', name: <path name>, type, inline }` (the path name is the alias the instance calls); a function of a test (N36's case 2) gives its WAT name, `__test_<prefix>_<name>`, with its source name for the label; the `ofTest` refusal and its message are removed (N37). `instantiate`'s key uses the path name or the WAT name, its label the source path (N31).
- `bindComptimeFuncs` in an instance binds the parameter to the nested function's path name; the instance's hidden captures are attached to the instance (`Instance.hidden`), so that calls of the parameter inside it are known to need them.
- N18: replace `assignsVariable(region, name)` with `assignsIn(conditions, region, name)`: part 1 walks the conditions and the region (nested bodies included) for targets that assign their root `name` (N13's rule, shared with step 4) and `set` patterns at any depth; part 2 looks up each callee, method name and comptime argument in the region and the conditions, and reads writes() of a nested function or comptime function parameter it finds. The call sites pass the conditions: `[expr.condition]` with the then-branch, `seen` plus `elif.condition` with an `elif`'s branch, `seen` with the `else`, `[exitCond]` with the rest of the block in `checkStmts`.
- N26: `BreakStmt`/`ContinueStmt` inside a nested function at `loopDepth === 0`: the error.
- N36/N37: in `checkTestDecl`, before registering a test item `FuncDecl` in module scope, compute its sets (step 4) with the test's scope as the scope around it. Capturing nothing: register it as today. Capturing, in a leaf test: do not register it in module scope; declare it as a nested function in the test's block scope (step 5) and check it in place. In a group: report N36's case 4 at each name of a group variable and register it as today. A nested test's scope gets the group's declarations but not its variables (a scope whose parent skips the group's variable bindings), with N36's message where a lookup would have found one.
- Warnings: `'f' is never used` for a nested function with no recorded use; the builtin warning of N7.

**codegen.ts.**

- `collectLocals` does not descend into `FuncDecl` statements; `stmtToWat` returns `''` for them.
- After each function (module function, instance, test function, test item function), emit its nested functions in pre-order (N20) with a variant of `funcToWat` that takes the captures and writes: extra params after its own (N21), extra results (N22), the epilogue and `returnToWat` push the written captures after the deferred expressions (N25, N27).
- `callToWat`: when the callee (after `ctx.calls` lowering) has captures, append `local.get` of the capture registers after the arguments; with writes, append the `local.set`s last first, and wrap in `(block (result <own>) ...)` unless the call is in statement position. `discardedExprToWat` emits the flat form for a direct call (N23) and drops the own results after the sets.
- In an instance with hidden captures, the hidden parameters are in `ctx.params` under a key that is not a source name (for example `@<declaredAt>`), and capture lookups go by identity.
- `mayChange`: also true at a call (or comptime argument) of a function whose writes include the variable (N19).
- `funcsInOrder`/`programToWat`/`emitTestDecl`: place the nested functions (N20); `extraSymbols`/`nameMap` carry nothing new (nested functions are called by their path names directly). In `emitTestDecl`, a capturing test item (N36's case 3) is not emitted where test items are, gets no `ctx.nameMap` entry, and is emitted after its test's function with that function's nested functions.
- N16's object-first order: in `coalesceIndexToWat`, the index path of `ifLetToWat`, `addressOfIndexToWat` (optional result) and `sliceToWat`, emit the object into its temporaries before the index (bounds) unless condition (a) or (b) holds, tested with `isDroppable`, `setsLocalOf` and `readsGlobal` on the two WAT strings (in `sliceToWat`, `keep` copies a `local.get` part of the object into its `__sl_` local when a bound's WAT sets that local).

**meta.ts, queries.ts.** N42. `documentSymbols`, `hover` (+ `hoverText`, the CLI `hover` command), `findReferences`, `gotoDefinition`, `rename` through the checker's `localDefs`/`references`; `buildMeta` walkers descend into nested function statements.

**instances.ts.** Per-instance listings: a nested function in a generic is listed as a local is.

**CLI / extension.** Nothing beyond what meta and queries give.

---

## 10. Choices the owner may want otherwise

Each is the simplest sound rule I found; the alternative is what I would do if the owner prefers it.

1. **Block scope for the name** (N5): seen from its declaration to the end of its block. Alternative: function scope like `let` (seen to the end of the function), which then needs a rule for a nested function that uses a loop variable or an `if let` binding and is called after that body (refuse such a call, or refuse such a capture).
2. **No forward calls, so no mutual recursion between nested functions** (N6). Alternative: a run of consecutive `func` statements is a group whose members see each other (as `let rec ... and`); N13 then computes the group's sets together, at the first member's declaration, as the union over the group (every member captures and writes what any of them does); the rest unchanged.
3. **Allowed in every block** (N2), loop bodies, branches, match arms, deferred `if`s and other nested functions included. Alternative: only directly in a function body; simpler, but then a lambda inside a loop that uses the loop variable has no replacement.
4. **No module name** (N7): a nested function cannot take the name of a function, generic, global, def, data block or import of the module. Alternative: it hides that name in its scope, as a parameter hides a module function (overloads of the name hidden too, `x.f()` included).
5. **No hiding of enclosing variables** (N8, N9): a nested function's parameters, results and variables cannot reuse the name of a variable it could capture, and nothing in its scope can take its name. Alternative: let its parameters hide enclosing variables (lambda-style code often reuses `a`, `b`, `x`); the capture rules then need "the variable a name means" instead of names.
6. **A nested function's name is its own in its whole function** (N8): no variable or other nested function of the function that declares it has the name, before or after it, in its block or another, like a `let`'s name. Alternative: allow the same name in disjoint blocks (two `func keep` in two loops, a `let keep` after the block), with WAT names numbered (`$f.keep`, `$f.keep:2`) and editor paths disambiguated; N8 then shrinks to "nothing in its scope takes its name".
7. **A builtin's name replaces the builtin in its scope, with a warning** (N7), as a module function and a comptime function parameter do. Alternative: refuse it.
8. **Whole variables are captured** (N13, N17): every part of a struct, slice or array held by value, if any part is used. Alternative: per part (`p.x` alone captured), fewer registers and more rules.
9. **Captures ordered structurally** (N13, N30): the variables of the function's own chain, outer function first and in each function's declaration order, then an instance's hidden captures, whose order is the given functions' in parameter order, first occurrence kept. Alternative: order of first use in the nested function's body; or hidden captures by the giver's module (in import order) and offset.
10. **Shared (by-reference) meaning through copy-in/copy-out with immediate write-back** (N14 to N16). Alternative: by-value captures (copied at the call, never written back): simpler, but it loses the motivating uses (counters, `exhausted = true`, accumulators).
11. **Captures and writes computed at the declaration, from names** (N13), and used alike by narrowing (N18), `mayChange` (N19) and the lowering: a variable named only in a nested function that `f` declares and never calls counts for `f` (which also gets `'h' is never used`). Alternative: an exact least fixed point over the calls in each function's own statements, computed after the outermost body, with a separate syntactic rule for narrowing (the first version of this design): one parameter fewer in that rare case, at the cost of two definitions, call-edge recording and errors sorted into place.
12. **Two pre-existing narrowing holes are closed by the same helper** (N18, section 11): a `set (i, j) = ...` in the region, and an assignment in the conditions the bounds come from (an `if` used as a value in a condition today). These change programs without nested functions: they become refused at the index. Alternative: keep the old check where no nested function is named, and fix the holes on their own issue.
13. **WAT name `$outer.inner`, placed right after its function, pre-order** (N20). Alternative: `$outer/inner`, or all nested functions at the end of the module (then the same-wasm twins put the lifted functions at the end).
14. **Statement-position calls flat, value-position calls with written captures in a `block`** (N23). Alternative: always a `block`: simpler codegen, a few bytes more per statement call, and E1 and E3's same-wasm twins no longer hold.
15. **Every nested function is emitted, and warned `'f' is never used` when nothing calls or gives it** (N20). Alternative: leave unused ones out of the output.
16. **A function at the top of a test is classified by its captures** (N36): one that uses the test's variables is a nested function of the test (no takeover of a module name, seen in that test only), one that does not stays a function of the test (12.4, with its known bugs), and one at the top of a group that names a group's variable is an error. This turns today's crash into a feature and leaves every program that works today unchanged. Alternatives: every function at the top of a test that holds no tests is a nested function, whatever it captures, and only group-level functions keep 12.4 (simpler, but it drops 12.4's takeover for leaf tests); or refuse a test function that reads a test variable, with a clear message.
17. **Functions declared in a test can be given for a comptime function parameter** (N37): a nested one as any nested function, a function of the test by its WAT name; the instance exists only in the test build. Alternative: keep 8.6's refusal for every function a test declares (the first version of this design), with the message reworded to `... must be declared at module level or in a function: 'helper' is declared in a test`.
18. **`break`/`continue` out of a nested function refused** (N26), while a `break` outside every loop of a module function stays a known bug. Alternative: fix the general case here too (`break is not inside a loop`).
19. **Lambda messages by rules on the first syntax error** (section 6, P1 to P6), no grammar change. Alternative: grammar near misses where safe (`|x| e` in `PrimaryExpr` is safe; `(x) => e` is not, it breaks `if (c) => 1 else => 2`), with the checker giving the message.
20. **Message wording**, notably `there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name` and `'g' is a nested function: it can only be called, or given for a comptime function parameter`.
21. **Editor presentation**: hover `nested in by_distance; captures center, compared (writes compared)`, document symbols named by path (`by_distance.closer`). Alternative: a hierarchical outline (`children`), plain names.
22. **Not generic** (N4). Alternative: allow comptime parameters on a nested function, its instances made per instance of the enclosing function.
23. **Narrowing reaches into a nested function's body** declared in the code a comparison narrows (N18). Alternative: narrowing stops at a function's boundary (a nested body is checked with no narrowing), which refuses `if i < 4 { func get() -> u32 => buf[i] ... }`.
24. **The order of a checked index and a range is fixed in this work** (N16): the object before the index, as reference 4 says, with today's instructions kept where the orders cannot differ. Alternative: state an exception in reference 4 ("the index of `??`, `if let` and `&xs[i]` is evaluated before the object") and in N16, and leave the lowering as it is.
25. **A group's variables are not seen in the tests nested in it** (N36), an error where today's checker accepts the read and the compiler then stops. Alternative: run a group's statements before each nested test (12.3's other fix), which would give the variables a value; a larger change to 12.3.

## 11. Risks, and bugs found on the way

**Bugs found.** All are pre-existing, and none is one of #37, #38, #40, #43, #61, #255, #39, #257, the bugs another workflow is fixing (checked against their titles). The first five are fixed by this work, because a rule here depends on them; report all six:

- **Narrowing misses `set` with a tuple pattern**: `if i < 12 { set (i, j) = (100000, 0)  return buf[i] }` passes the checker and reads past `buf` unchecked. `probes/n1.ents` passes `check`, and its test fails (out-of-bounds load). `assignsVariable` (checker.ts) only looks at an `AssignmentStmt` with an `IdentExpr` target and a `SetStmt` with an `IdentPattern`. N18's helper covers it (choice 12).
- **Narrowing leaves the conditions out of the region**: an assignment later in the condition, after the comparison, is not seen, nor is an earlier condition's assignment for an `elif` or `else`. `if i < 4 && (if true { i = 100000  true } else { false }) { return buf[i] }` passes `check` and loads unchecked, and so do the guard and `else` forms (the soundness critique's probe `n1.ents`, not kept here, functions `c1`, `c2`, `c3`). The region passed to `withNarrowing` is the branch, the `elif` node or the rest of the block alone. N18's region covers it (choice 12).
- **A checked index or a range reads its object after its index**: `xs[e] ?? d`, `if let v = xs[e]`, an optional `&xs[e]` and `xs[a..b]` read the object's registers after evaluating the index (bounds), against reference 4. The soundness critique's probe `s1.ents` (not kept here) gives `s1(5)` = 60 (left to right: 999) and `s3(5)` = 5 (left to right: 8); `s2.ents` gives `first_of_old(0)` = 1 (3) and `first_of_old(2)` = 99 (4). N16 fixes the lowering (choice 24).
- **A function at the top of a test that reads a test's `let` passes the checker and stops the compiler** (`Unknown identifier 'x'` in `identToWat`): `probes/t1.ents`. N36 makes it a nested function of the test.
- **A nested test that reads its group's `let` passes the checker and stops the compiler** (`Unknown identifier 'base' at offset 63`): the simplicity critique's probe `grpvar.ents` (not kept here). The group's scope is the nested test's scope's parent, variables included. N36 cuts the variables out (choice 25).
- Not fixed here: a group's statements are checked and never run (12.3's known bug); N36 makes the cases where that matters for functions an error, and leaves the rest as it is.

**Risks for the implementation:**

1. The codegen reads its own WAT text (`splitMultiValue`, `isSingleExpr`, `trySplitMultiValue`, `useTwice`, `setsLocalOf`, `STATEMENT`, `isRepeatable`). The value-position `block` keeps a capturing call one expression with the call's own results; the flat form must be emitted only where the consumer is a statement. Test a capturing call as a builtin operand (`max(n, bump())`), as an assigned value whose target address reads a written capture, and as the value of a multi-register `let`.
2. N16, N18 and N19 are soundness rules: without them a checked index reads the wrong object, a narrowed index is used after a nested call (or a later operand of its condition) changed it (an unchecked out-of-bounds access), or a loop count is re-read after a nested call changed it. The test plan's mutation checks (8.4.4) guard them.
3. Test functions are registered in module scope and reach later tests today (12.4's known bugs). A capturing one is never registered there (N36): the checker declares it in the test's block scope and the codegen gives it no `nameMap` entry, so nothing has to be withdrawn afterwards.
4. Cross-module instances given a nested function (N33) rest on the extern machinery of 8.8; only a loader unit test can cover it.
5. The checker checks some expressions twice (looks, builtin operands checked again): a `func` statement inside such an expression (an `if` used as an operand) must declare once, through `declared`, and its sets must be computed once.
6. Inside an instance with hidden captures, the hidden parameters must be keyed by the variable's identity, not its name: the generic's body can have a variable of the same name.
7. Another workflow is changing "already declared" messages to say where the first declaration is: the spec errors lines here match only the part after the colon, and the name checks of N7 to N9 sit beside the code it changes (merge conflicts likely in checker.ts and in the reference's lists of names in 3.3, 4.7 and 5.2).
8. The same workflow's #38 (a parameter or result named like a def) touches `bindFields`, where N9's check also goes.
9. The parse-message rules can still label a rare non-lambda error as a lambda (`x => 1` outside a `match`, a stray `||` where an operand is expected); the message still says what is written instead.
10. The object-first order (N16) touches the lowering of `??`, `if let`, `&` and ranges, which many examples use. Conditions (a) and (b) are meant to keep every example's instructions; `golden.test.ts` is the check, and a changed example means a condition is wrong, not that the bytes should be updated.
11. `settleLiterals` must not run at the end of a nested body (it would settle the outer function's pending literals early).
12. One definition of what a function assigns serves narrowing, `mayChange` and the lowering (N13, N18, N19). Only `mayChange`'s direct part keeps `assignedRoot`, for the reason N19 gives. The Rust rewrite implements N13 once; E7, E8, E8b and E25 pin it.
13. No same-wasm example covers a value-position call with written captures (its hand-written twin needs one more local), so that shape is pinned only by the codegen unit tests and the by-reference oracle (8.4.2).
14. N8 needs a function's own names before its body is checked (a later `let` counts), and N13 needs a walk of a nested body before it is checked. Both are syntactic walks over the AST with the current scope; neither may check an expression (that would record types and errors early).
15. The narrowing fix refuses programs that assign a narrowed variable in a condition before the comparison (`if reset() && i < 4`), which are sound. They are rare (none in the examples), and the message says to use `if let` or `??`.

## 12. Critique responses

Each problem the two critiques raised, in their order, with what changed. Where a suggestion was not taken, a "Rejected:" note says why.

### First critique (soundness)

1. **Blocker: a comparison's region leaves out the conditions.** Accepted. N18 now defines the region as the narrowed code together with every condition the bounds come from: all of `c` for `if c` and `... when c`; for an `elif` or `else`, every earlier condition of the chain too; for a guard, `c` and the rest of the block. The checker's helper takes the conditions and the region (section 9). E8 gains `at_and` (`if i < 4 && far()`) and `at_guard` (the guard form). The three `if`-in-a-condition forms of the soundness critique's `n1.ents` are checker regression tests (8.3), since the fix also refuses them without nested functions (choice 12). The bug is in section 11.
2. **Major: a checked index reads its object after its index.** Accepted, by fixing the lowering (N16, "The object before its index"): `coalesceIndexToWat`, the index path of `ifLetToWat`, `addressOfIndexToWat` and `sliceToWat` evaluate the object first. Today's instructions are kept where conditions (a) and (b) show the orders cannot differ, which keeps every example's bytes. E23 asserts `first_of_old(0) == 3` and `first_of_old(2) == 4`. Reference 4 gains one explicit sentence. The by-reference oracle (8.4.2) and the codegen unit tests now cover slices with `??`, `if let`, `&xs[i]` and ranges. The alternative, an exception in reference 4, is choice 24.
3. **Minor: hidden captures have no defined order.** Accepted. The order is now structural (N13, N30): the variables of the function's own chain first (outer function first, each in declaration order), then the hidden captures in the instance's order. That order is the given functions' captures in comptime-parameter order, first occurrence kept. N30's claim about draining is corrected: every set is known at its declaration, so an instance's hidden captures are known when it is asked for, whatever the drain order. `count_seen` is worked through in N30, and generics.test.ts and loader.test.ts pin it in one file and across modules.
   Rejected: ordering hidden captures "by the giver's module in import order, then offset". Import order is one more order to define (a module can be reached by several import paths), while the comptime parameters' order is already in the generic's text and never compares offsets.
   Rejected: a section 9 note that such an instance's hidden captures are computed after the requesting instance's body is checked. With the sets computed at declarations (second critique, problem 1), they are known when the instance is asked for, so no such ordering is needed.
4. **Minor: mixed register targets.** Accepted for N13 and N18: "assigns its root" is defined once, suffix by suffix (fields, tuple elements and indexes of values held in registers assign; `.*`, type views, ranges and steps through a pointer, slice or many-pointer go to memory). `poked` joins E6 (`b.arr[1] = 9`, `a[1][0] = 7`, 97), and the unit tests add `s.p.x = v` (uses only).
   Rejected: using the same definition for `mayChange`'s direct part. That part decides whether a loop count may be re-read, and a count that may be re-read is a field path of a variable (`steadyRead`), never an array element, so an index step cannot change it. Widening it would copy counts in existing code such as `for i in s.n { s.arr[i] = 0 }` and change examples' bytes. `mayChange`'s part for calls does use writes() (N19), which follows the full definition, so the Box case is written back.
5. **Minor: recursion refused narrowing of the function's own parameter.** Accepted. With one definition (second critique, problem 1), writes(g) holds only variables seen at g's declaration, so a call never assigns the variables of a new activation, and the case passes with no special rule. `total` is a passing spec example (E8b).
6. **Minor: N25 left out the deferred expressions at the end of a body.** Accepted. N25 now gives the complete order at each exit, matching a module function's (at the end of a body the defers run before the named results are read; at a bare `return` after, the known bug), with the captures always last. E24 asserts `outer() == 75`.
7. **Minor: N32 contradicted N34.** Accepted. N32 is reworded as suggested, and the same sentence is a new edit of 8.8 (section 7, edit 21).

### Second critique (simplicity)

1. **Major: two definitions of what a nested function assigns.** Accepted as suggested. N13 computes seen, uses, assigns, calls, captures and writes once, at the declaration, from names: uses cover the whole body with the nested bodies, and calls cover the nested functions and comptime function parameters seen at the declaration that the body names as a callee, a method or an argument. N18 and N19 read the same sets. Gone: the least fixed point, `ownerOf`, call-edge recording, the pass after the outermost body, and the sorting of N40's errors into place (section 9, risks 10 and 12). Now known at the declaration: N36's classification and N40's errors. The one cost, a variable named only in an uncalled nested function counting for its parent, is stated in N13 and choice 11.
2. **Major: a comptime function parameter was not followed.** Accepted. N13's calls(f) includes comptime function parameters, each counting as the function given for it in the instance. E25 (`each_twice`, in 8.6) pins it as a spec example.
3. **Major: narrowing inside a nested body was unstated.** Accepted, choosing to accept such programs. N18 ("Into a nested function's body") gives the rule and its justification. E8b pins the passing `at` with `get` and the refused sibling that declares `far` in the region. The alternative, stopping at a function boundary, is choice 23.
4. **Major: tests on 12.4's machinery.** Accepted as suggested: N36 decides at the declaration, from the captures. A function at the top of a test that captures nothing stays a function of the test (12.4). One that captures, in a test that holds no tests, is a nested function of the test in every respect: N5 to N10 apply, it takes no module name, and it is never registered in module scope, so neither the checker nor the codegen (`nameMap`) has anything to withdraw. One at the top of a group that names a group's variable is an error at that name. This settles (a) the takeover, (b) the codegen leak and (c) the timing, and drops the nested-test call error.
   Rejected: making every function in a leaf test a nested function. It would remove 12.4's takeover for programs that work today, so it is the owner's call: it is choice 16's alternative.
5. **Minor: a nested test reading its group's `let` crashes codegen.** Accepted. It is reported as an existing bug (section 11). N36 states the rule: a group's variables are not seen in its nested tests, with a message naming the group. The same scope cut fixes it.
6. **Minor: positional capture order.** Accepted, with the structural order of N13 and N30 (see the first critique's problem 3). Unit tests in codegen, generics and loader pin it.
7. **Minor: two scopes in the name rules.** Accepted. N8 is now the one rule: a nested function's name is its own in its whole function, before or after it, in any block, as a `let`'s is. It folds in N7's last point and N10's exception (the old choice 23), with one message, `a nested function's name is its own in the whole function that declares it`, at the later declaration. N8's example and E14 show it both ways. Choice 6 keeps the numbered-WAT-names alternative.
8. **Minor: N37 contradicted N29 and N36.** Accepted, taking choice 17's alternative. A function declared in a test can be given for a comptime function parameter: a nested one as any nested function, a function of the test by its WAT name. The instance exists only in the test build. 8.6's refusal and its message are removed, and N29 has no exception. N37 has the sorting test (E20).
9. **Minor: P1, P4 and P6 misfire.** Accepted. P1 needs `||` or a parameter-list shape closed by `|` (a stated regular expression). P4 needs `fn` at the start of a statement or item, or after `(` or `,`, followed by a parameter list. P6 tests ohm's expected `"}"` instead of counting braces (verified: `"}"` is expected at `export` in a body and in a test, and not at module level). Only the canonical forms are spec examples. The reference says other syntax errors keep the generic message, and the near shapes are parser unit tests.
10. **Minor: pre-order missing from the draft.** Accepted. The draft's "In WebAssembly" paragraph states it, and E21 (`a`, `b`, `c`, `d`, three levels) has a same-wasm twin whose functions are written in that order (the twin compiles today, emitting `a, b, c, d`).
