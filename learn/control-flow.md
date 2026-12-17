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

There are three loops. `while` tests its condition before each pass, `loop` runs until something leaves it, and `for` counts or walks.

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

`(a, b) = (b, a % b)` assigns both at once, so the swap needs no temporary. `return count when n == 0` is a `return` with a condition. `break when` and `continue when` work the same way, and they keep a loop's exits on one line each.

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

func index_of(xs: []u8, b: u8) -> i32 {
  for i, x in xs {
    return i as i32 when x == b
  }
  return -1
}

test "walking" {
  assert max_of(&[3, 9, 2]) == 9
  assert index_of("encantis", 'c') == 2
  assert index_of("encantis", 'z') == -1
}
```

`max` is a builtin, and so are `min`, `abs`, `sqrt` and the bit counts. `xs[0] ?? 0` is the first element, or 0 when there isn't one: a slice's length is only known when the program runs, so indexing one may miss, and `??` says what to use then. The [memory chapter](memory.md) has more on this.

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

Next: [functions](functions.md).

<!-- spec:end -->
