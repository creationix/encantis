---
image: /site/share.png
---
# Control flow

<!-- spec:begin compile -->

## if

`if` takes a `bool` and a block, then any number of `elif`s and an optional `else`. Braces are required, parentheses aren't.

```ents
func sign(x: i32) -> i32 {
  if x > 0 {
    return 1
  } elif x < 0 {
    return -1
  } else {
    return 0
  }
}

test "sign" {
  assert sign(42) == 1
  assert sign(-7) == -1
  assert sign(0) == 0
}
```

An `if` with an `else` is also a value: each branch's last expression is what it gives. That's how Encantis writes a conditional expression, so there's no `?:`. Its type comes from its branches, as an operator's comes from its operands, not from where it goes. Branches that are all constants take the type wanted, as a literal does, where it holds each of them: where a `u8` is wanted they are a `u8`.

```ents
func larger(a: u32, b: u32) -> u32 => if a > b { a } else { b }

func grade(score: u32) -> u8 => if score >= 90 { 'A' } elif score >= 80 { 'B' } else { 'C' }

test "if as a value" {
  assert larger(3, 9) == 9
  assert grade(95) == 'A'
  assert grade(85) == 'B'
  assert grade(10) == 'C'
}
```

## Loops

There are three loops. `while` tests its condition before each pass, `loop` runs until something leaves it, and `for` counts or walks. A `while let` goes on for as long as there is a value: `while let node = at { ... at = node.next }` walks a linked list.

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

`(a, b) = (b, a % b)` assigns both at once, so the swap needs no temporary: both values go on wasm's stack, then into the two locals. `return count when n == 0` is a `return` with a condition: an `if` around a wasm `return`. `break when` and `continue when` work the same way, and they keep a loop's exits on one line each.

A parameter is a variable like any other: `gcd` changes `a` and `b`, and `digits` changes `n`.

### Counting

`for i in n` runs its body `n` times, with `i` going from 0 to `n - 1`. There's no range form like `2..10`: count from zero and add the start.

```ents
func squares(n: u32) -> u32 {
  let sum: u32 = 0
  for i in n {
    sum += i * i
  }
  return sum
}

// The sum of the numbers from lo up to hi, hi left out.
func span(lo: i32, hi: i32) -> i32 {
  let t: i32 = 0
  for k in hi - lo {
    t += lo + k as i32
  }
  return t
}

test "counting" {
  assert squares(4) == 14
  assert span(2, 5) == 9
  assert span(5, 2) == 0
}
```

The count is computed once, before the first pass, and a negative one runs no passes. `i` is always a `u32`.

### Walking

`for x in xs` runs once for each element of a slice or an array. `for i, x in xs` names the index too.

```ents
func max_of(xs: []i32) -> i32 {
  let best = xs[0] ?? 0
  for x in xs {
    best = max(best, x)
  }
  return best
}

// The index of the first b, or xs.len when there is none.
func index_of(xs: []u8, b: u8) -> u32 {
  for i, x in xs {
    return i when x == b
  }
  return xs.len
}

test "walking" {
  assert max_of(&[3, 9, 2]) == 9
  assert index_of("encantis", 'c') == 2
  assert index_of("encantis", 'z') == 8
}
```

`max` is a builtin, and so are `min`, `abs`, `sqrt` and the bit counts. `xs[0] ?? 0` is the first element, or 0 when there isn't one: a slice's length is only known when the program runs, so indexing one may miss, and `??` says what to use then. The [memory chapter](memory.md) has more on this.

### Leaving a block

`break` leaves the nearest loop or `do` around it, and `continue` goes on with the next pass of the nearest loop. To leave something further out, give it a name. `do name { }` runs its body once, and `break name` leaves it from anywhere inside, also from inside loops. A `loop` can have a name too, and `continue name` goes back to its top.

```ents
// The index of the first row with no 0 in it, or 3.
func clean_row(grid: *[3][3]u8) -> u32 {
  for i, &row in grid {
    do dirty {
      for c in row {
        break dirty when c == 0    // on to the next row
      }
      return i                     // only when no cell was 0
    }
  }
  return 3
}

test "do" {
  assert clean_row(&[[1, 0, 2], [3, 4, 5], [0, 0, 0]]) == 1
  assert clean_row(&[[0, 1, 1], [1, 0, 1], [1, 1, 0]]) == 3
}
```

Without the `do`, this would take a flag that the inner loop sets and the outer one tests after it, or a helper function that returns from the inner loop. The `do` is smaller than both: a wasm `block`, with one `br_if` out of it. A `do` can also go without a name, `do { }`; then a plain `break` inside it leaves it, as it leaves the nearest loop, while a `continue` passes it by and goes to the loop around. The [reference](../docs/encantis.md#do-and-labels) has the rules.

## Choosing among values

There's no `switch`: an `if` with `elif`s compares a value with each case in turn.

```ents
func days_in(month: u32, leap: bool) -> u32 {
  if month == 2 {
    return if leap { 29 } else { 28 }
  } elif month == 4 || month == 6 || month == 9 || month == 11 {
    return 30
  }
  return 31
}

func kind(c: u8) -> u8 => if c == ' ' || c == '\t' || c == '\n' { 's' } elif c >= '0' && c <= '9' { 'd' } else { '?' }

test "choosing" {
  assert days_in(2, true) == 29
  assert days_in(9, false) == 30
  assert days_in(12, false) == 31
  assert kind('7') == 'd'
  assert kind('\t') == 's'
}
```

An enum is taken apart with `if let` and `elif let`, which the [structs chapter](structs.md) covers.

## What it compiles to

wasm has no `goto`: its control flow is `block`, `loop` and `if`, and `br` leaves a block or goes back to the top of a loop. Encantis's statements are those, one for one. A `while` is a `loop` inside a `block`, with a `br_if` that leaves when the condition fails. A `return ... when` is an `if` around a `return`. A count loop tests its count once, then steps `i` and tests it at the bottom.

```ents
export func larger(a: u32, b: u32) -> u32 => if a > b { a } else { b }

export func gcd(a: u32, b: u32) -> u32 {
  while b != 0 {
    (a, b) = (b, a % b)
  }
  return a
}

export func digits(n: u32) -> u32 {
  let count: u32 = 0
  loop {
    count += 1
    n /= 10
    return count when n == 0
  }
}

export func squares(n: u32) -> u32 {
  let sum: u32 = 0
  for i in n {
    sum += i * i
  }
  return sum
}

// Whether n has a divisor other than 1 and itself.
export func composite(n: u32) -> bool {
  do found {
    for d in n {
      break found when d > 1 && n % d == 0
    }
    return false
  }
  return true
}
```

```wat
(func $larger (param $a i32) (param $b i32) (result i32)
  (if (result i32) (i32.gt_u (local.get $a) (local.get $b))
    (then (local.get $a))
    (else (local.get $b))))
(func $gcd (param $a i32) (param $b i32) (result i32)
  (block $break
    (loop $continue
      (br_if $break (i32.eqz (i32.ne (local.get $b) (i32.const 0))))
      (local.get $b) (i32.rem_u (local.get $a) (local.get $b))   ;; both values on the stack
      (local.set $b)
      (local.set $a)
      (br $continue)))
  (local.get $a))
(func $digits (param $n i32) (result i32)
  (local $count i32)
  (local.set $count (i32.const 0))
  (block $break
    (loop $continue
      (local.set $count (i32.add (local.get $count) (i32.const 1)))
      (local.set $n (i32.div_u (local.get $n) (i32.const 10)))
      (if (i32.eq (local.get $n) (i32.const 0)) (then (local.get $count) (return)))
      (br $continue)))
  (unreachable))
(func $squares (param $n i32) (result i32)
  (local $sum i32)
  (local $i i32)
  (local.set $sum (i32.const 0))
  (local.set $i (i32.const 0))
  (if $break (local.get $n)
    (then
      (loop $__next
        (block $continue
          (local.set $sum (i32.add (local.get $sum) (i32.mul (local.get $i) (local.get $i)))))
        (br_if $__next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n))))))
  (local.get $sum))
(func $composite (param $n i32) (result i32)
  (local $d i32)
  (block $found                                          ;; do found
    (local.set $d (i32.const 0))
    (if $break (local.get $n)
      (then
        (loop $__next
          (block $continue
            (br_if $found                                ;; break found when ...
              (if (result i32) (i32.gt_u (local.get $d) (i32.const 1))
                (then (i32.eq (i32.rem_u (local.get $n) (local.get $d)) (i32.const 0)))
                (else (i32.const 0)))))
          (br_if $__next (i32.lt_u (local.tee $d (i32.add (local.get $d) (i32.const 1))) (local.get $n))))))
    (i32.const 0) (return))
  (i32.const 1))
```

The swap in `gcd` puts both new values on wasm's stack and then sets the two locals: no temporary. The `do` in `composite` is a `block` named for it, and `break found when` one `br_if` out of it, through the loop. A `return` that ends a body leaves its value where the function ends, with no `return` instruction. `digits` can't reach its end, as only its `return` leaves the loop, so it ends in an `unreachable` that never runs, for the validator. An unoptimized build tests `b != 0` with an `i32.ne` and an `i32.eqz`, and keeps that `unreachable`; a release build trims both.

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `if c { } elif d { } else { }` | `(if c (then ...) (else (if d ...)))` | one |
| `if c { a } else { b }` as a value | `(if (result i32) ...)`, so only one branch runs; `--release` may make it a `select` where both branches are plain values | several |
| `while c { }` | `(block $break (loop $continue (br_if $break (i32.eqz c)) ... (br $continue)))` ([more](wasm.md#control-flow)) | several |
| `for i in n { }` | a test of `n`, then a `loop` that steps `i` and branches back while `i < n` ([more](wasm.md#loops)) | several |
| `for x in xs { }` | a `loop` that loads each element through a pointer and counts down the elements left | several |
| `break`, `break when c` | `br $break`, `br_if $break c` | one |
| `continue when c` | `br_if $continue c` | one |
| `do name { }` | `(block $name ...)` | free |
| `break name when c` | `br_if $name c`, from any depth | one |
| `loop name { }`, `continue name` | `(block $name.break (loop $name ...))`, `br $name` | one |
| `return x when c` | `(if c (then x (return)))` | one |
| `(a, b) = (b, a % b)` | both values on the stack, then two `local.set`s | free |
| `xs[0] ?? 0` | an `i32.lt_u` against the length, and an `if` ([more](wasm.md#indexes-proven-or-checked)) | check |
| an `if`/`elif` chain on a value | one comparison after another: never a `br_table` | several |

Next: [functions](functions.md).

<!-- spec:end -->
