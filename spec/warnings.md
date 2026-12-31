# Warnings

What the checker warns of (reference, Tools), and what it doesn't. A `warnings` block lists every warning of the example before it, in the order of the source, and an empty one says that there are none. The page is one compile region: each module is compiled, as a warning stops no build.

<!-- spec:begin compile -->

## Arithmetic that is widened too late

Where `+`, `-`, `*`, `<<` or the negation of an unsigned value may give a number that its type does not hold and the wider one would (reference 2.10). The warning says what is computed in which type, and the two things to write instead.

```ents
export func square(a: u8) -> u32 => a * a
export func thrice(a: u8) -> u16 => 3 * a
export func sum(a: u8, b: u8) -> i32 => a + b
export func less(a: u32, b: u32) -> i64 => a - b
export func from(a: u8) -> i32 => 1 - a
export func negated(a: u8) -> i32 => -a
export func shifted(a: u32, n: u32) -> u64 => a << n
export func bit(n: u32) -> i64 => 1 << n
export func typed(n: u32) -> u64 => 1:u32 << n
export func whole(a_name_that_is_long: u8) -> u32 => (a_name_that_is_long + 200) * a_name_that_is_long * a_name_that_is_long
```

```warnings
a * a is computed as u8 and can wrap before it widens to u32: write (a as u32) * a, or (a * a) as u8 if the wrap is meant
3 * a is computed as u8 and can wrap before it widens to u16: write 3 * (a as u16), or (3 * a) as u8 if the wrap is meant
a + b is computed as u8 and can wrap before it widens to i32: write (a as i32) + b, or (a + b) as u8 if the wrap is meant
a - b is computed as u32 and can wrap before it widens to i64: write (a as i64) - b, or (a - b) as u32 if the wrap is meant
1 - a is computed as u8 and can wrap before it widens to i32: write 1 - (a as i32), or (1 - a) as u8 if the wrap is meant
-a is computed as u8 and can wrap before it widens to i32: write -(a as i32), or (-a) as u8 if the wrap is meant
a << n is computed as u32 and can wrap before it widens to u64: write (a as u64) << n, or (a << n) as u32 if the wrap is meant
1 << n is computed as i32 and can wrap before it widens to i64: write 1:i64 << n, or (1 << n) as i32 if the wrap is meant
1:u32 << n is computed as u32 and can wrap before it widens to u64: write 1:u64 << n, or (1:u32 << n) as u32 if the wrap is meant
this is computed as u8 and can wrap before it widens to u32: widen its operands first, or write as u8 after it if the wrap is meant
```

Several operations in one type are one warning, and what to write widens the first operand of each that can wrap. One in a branch is written there. The operand of a wider operator widens too.

```ents
export func several(a: i32, b: i32, c: i32, d: i32) -> i64 => a * b - c * d
export func around(a: i32, b: i32) -> i64 => (a + b) * (a - b)
export func quotient(a: i32, b: i32) -> i64 => a / b * a
export func under(a: i32, b: i32) -> i64 => -(a + b)
export func branch(c: bool, a: u8) -> u32 => if c { a * a } else { 7 }
export func inside(c: bool, a: i32, b: i32) -> i64 => (if c { a * b } else { 1 }) + b
export func operand(t: i64, a: i32, b: i32) -> i64 => t + a * b
export func compared(t: i64, a: i32, b: i32) -> bool => t < a * b
```

```warnings
a * b - c * d is computed as i32 and can wrap before it widens to i64: write (a as i64) * b - (c as i64) * d, or (a * b - c * d) as i32
(a + b) * (a - b) is computed as i32 and can wrap before it widens to i64: write ((a as i64) + b) * ((a as i64) - b), or ((a + b) * (a - b)) as i32
a / b * a is computed as i32 and can wrap before it widens to i64: write ((a / b) as i64) * a, or (a / b * a) as i32
-(a + b) is computed as i32 and can wrap before it widens to i64: write -((a as i64) + b), or (-(a + b)) as i32
a * a is computed as u8 and can wrap before it widens to u32: write (a as u32) * a, or (a * a) as u8
(if c { a * b } else { 1 }) + b is computed as i32 and can wrap before it widens to i64: write (if c { (a as i64) * b } else { 1 }) + b, or ((if c { a * b } else { 1 }) + b) as i32
a * b is computed as i32 and can wrap before it widens to i64: write (a as i64) * b, or (a * b) as i32
a * b is computed as i32 and can wrap before it widens to i64: write (a as i64) * b, or (a * b) as i32
```

It is said wherever a value widens: at a `let`, an assignment, a `return`, an argument, a receiver, a field, an operand of a builtin, a type written on it, and in a nested function.

```ents
type P = (x: u32, y: u8)

export func take(x: u32) -> u32 => x
export func f(a: u8, b: u8) -> u32 {
  let x: u32 = a * 2
  x = a * 3
  x += a * 4
  func inner() -> u32 => a * 5
  let p = P(a * 6, a * 7)
  return a * 8 when x == take(a * 9) + (a * 10).take() + inner() + p.x
  return max(a * 11, 7:u32) + (a * 12):u32
}
```

```warnings
a * 2 is computed as u8
a * 3 is computed as u8
a * 4 is computed as u8
a * 5 is computed as u8
a * 6 is computed as u8
a * 8 is computed as u8
a * 9 is computed as u8
a * 10 is computed as u8
a * 11 is computed as u8
a * 12 is computed as u8
```

A cast or a type that says the wrap is meant ends the warning, and changes nothing of the module.

```ents
export func low(a: u8) -> u32 => (a * a) as u8
export func typed(a: u8) -> u32 => (a * a):u8
```

```warnings
```

```ents same-wasm
export func low(a: u8) -> u32 => a * a
export func typed(a: u8) -> u32 => a * a
```

Nothing is said where nothing is widened, where what is known of the operands rules the wrap out, of a step by a constant, of a number below 0 that no unsigned type holds, and of an operator that does not grow its operands.

```ents
// Nothing is widened, or a variable was given it first
export func same(a: u8) -> u8 => a * a
export func kept(a: u8) -> u32 { let v = a * a  return v }

// Ranges, and the types that were cast
export func ranged(a: u8#16, b: u8#16) -> u32 => a * b
export func masked(a: u8) -> u32 => (a & 15) * 17
export func tested(a: u8) -> u32 { return 0 when a > 100  return a * 2 }
export func wide(a: u8, b: u8) -> u64 => (a as u32) * b
export func both(a: i16, b: i16) -> i64 => (a as i32) * b + (b as i32) * 3
export func bit(n: u32#32) -> u64 => 1:u32 << n

// A comparison
export func gap(a: u32, b: u32) -> i64 { return 0 when a < b  return a - b }
export func over(a: u32, b: u32) -> i64 => if b <= a { a - b } else { 0 }

// A step by a constant
export func next(a: u32) -> u64 => a + 1
export func digit(c: u8) -> i32 => c - '0'

// No wider unsigned type holds a number below 0
export func below(a: u8, b: u8) -> u32 => a - b
export func negated(a: u8) -> u32 => -a

// Only the least number of a signed type has no negation in it
export func opposite(a: i32) -> i64 => -a
export func either(a: i32, c: bool) -> i64 => -(if c { a } else { -a })

export func quotient(a: u8, b: u8) -> u32 => a / b
export func mixed(a: u8, b: u8) -> u32 => a ^ b
export func flipped(a: u8) -> u32 => ~a
```

```warnings
```

A generic says it once, where it is declared, whatever it is instantiated with, and where nothing instantiates it.

```ents
export func f(comptime T: int, v: T, a: u8) -> u32 => a * a
export func alone(comptime T: int, v: T, a: u8) -> u16 => a + a
export func g(a: u8) -> u32 => f(1:i32, a) + f(1:i64, a)
```

```warnings
a * a is computed as u8
a + a is computed as u8
```

## A copy that is written and never read

A variable that is given a struct or an array out of memory is a copy (reference 9.6). Where every use of it writes a part, what is written is lost.

```ents
type Pool = (n: u32, rows: [4][3]u8)
type P = (x: i32, y: i32)

export func one(p: *mut Pool, i: u32#4) { let r = p.rows[i]  r[0] = 9 }
export func more(p: *mut Pool, i: u32#4) { let r = p.rows[i]  r[0] = 9  r[1] += 8 }
export func first(ps: []mut P) { if let s = ps[0] { s.x = 1 } }
export func pointed(p: *mut P) { let q = p.*  q.x = 1 }
```

```warnings
'r' is a copy of p.rows[i], and what is written to it is never read: to change it in memory, write let r = &p.rows[i]
'r' is a copy of p.rows[i], and what is written to it is never read: to change it in memory, write let r = &p.rows[i]
's' is a copy of ps[0], and what is written to it is never read: to change it in memory, write if let s = &ps[0]
'q' is a copy of p.*, and what is written to it is never read: to change it in memory, write let q = p
```

A copy that is read, one that nothing writes, one that is assigned whole, what is no copy of memory, and what a const pointer gives, which can be written nowhere else, are no mistakes.

```ents
type Pool = (n: u32, rows: [4][3]u8)

export func stored(p: *mut Pool, i: u32#4, j: u32#4) { let r = p.rows[i]  r[0] = 9  p.rows[j] = r }
export func used(p: *mut Pool, i: u32#4) { let r = p.rows[i]  r[0] = r[1] }
export func unwritten(p: *mut Pool, i: u32#4) { let r = p.rows[i] }
export func again(p: *mut Pool, i: u32#4, j: u32#4) { let r = p.rows[i]  r = p.rows[j]  r[0] = 9 }
export func literal() { let r = [1:u8, 2, 3]  r[0] = 9 }
export func address(p: *mut Pool, i: u32#4) { let r = &p.rows[i]  r[0] = 9 }
export func const_one(p: *Pool) { let r = p.rows[1]  r[0] = 9 }
```

```warnings
```

## A name that nothing uses

A function, `def`, `data` block or `global` that nothing uses and that is not exported, and a nested function that its function neither calls nor gives (reference 3). What a test uses is used, and a call of a function by itself is a use. A type, a parameter and a variable get no warning.

```ents
def k = 5
def spare = 6
data bytes = [1:u8, 2]
data text = "never"
global total: u32 = 0
type Unused = (x: u32)

func helper(x: u32) -> u32 => x
func f(x: u32) -> u32 => helper(x)
func method(x: u32) -> u32 => x
func each(comptime T: int, x: T) -> T => kept(x)
func kept(comptime T: int, x: T) -> T => x
func again(n: u32) -> u32 => if n == 0 { 0 } else { again(n - 1) }
func unused(x: u32) -> u32 => 1

export func out() -> u32 {
  func inner() -> u32 => 1
  func called() -> u32 => 2
  let idle = 3
  return called()
}

test "outer" {
  test "inner" {
    let n: u32 = 1
    total = 2
    assert f(k) == 5 && bytes[0] == 1 && n.method() == 1 && each(n) == 1 && total == 2
  }
}
```

```warnings
'spare' is never used
'text' is never used
'unused' is never used
'inner' is never used
```

What a generic names is used by it, also where nothing instantiates it. A name that it declares itself is not the module's.

```ents
global calls: u32 = 0

func helper(a: u32) -> u32 => a + 1
func inner(comptime T: type, a: T) -> T => a
export func outer(comptime T: int, a: T) -> u32 {
  calls += 1
  return helper(3) + (inner(a) to u32)
}
func shadows(comptime T: type, helper2: T) -> T => helper2
func helper2(a: u32) -> u32 => a
```

```warnings
'shadows' is never used
'helper2' is never used
```

## A function named like a builtin

A function with a builtin's name takes its place (reference 10), and each is said once: of the module, nested, in a test, and a comptime function parameter. A parameter that holds a value and a variable replace nothing.

```ents
func max(a: f64, b: f64) -> f64 => if a > b { a } else { b }
func min(comptime T: type, a: T, b: T) -> T => a
func maximum(a: u32) -> u32 => a
func pick(a: u32, b: u32) -> u32 => a * 100 + b
func app(comptime abs: (u32, u32) -> u32, a: u32) -> u32 => abs(a, 1)
func id(comptime f: (u32, u32) -> u32, floor: u32) -> u32 => f(floor, 1)

export func f(a: u32, b: f64, sqrt: f64) -> f64 {
  func ctz(x: u32) -> u32 => x
  let popcnt = min(a, a) + maximum(a) + app(pick, a) + id(pick, a) + ctz(a)
  return max(b, b) + sqrt(sqrt) + popcnt to f64
}

test "t" {
  func ceil(x: f64) -> f64 => x
  assert ceil(1.5) == 1.5
}
```

```warnings
'max' replaces the builtin max in this module
'min' replaces the builtin min in this module
'abs' replaces the builtin abs in the body of 'app'
'ctz' replaces the builtin ctz in the body of 'f'
'ceil' replaces the builtin ceil in the body of test "t"
```

## A variant that an earlier branch takes

A chain of `if let` on one variable, where a branch names a variant again (reference 5.1): the later branch never runs. Two chains, and a chain on two values, name what they like.

```ents
enum Light { Red, Yellow, Green }

export func twice(l: Light) -> u32 => if let Red = l { 1 } elif let Yellow = l { 2 } elif let Red = l { 3 } elif let Red = l { 4 } else { 5 }
export func chains(l: Light) -> u32 {
  if let Red = l { return 1 }
  if let Red = l { return 2 }
  return 3
}
export func values(l: Light, m: Light) -> u32 => if let Red = l { 1 } elif let Red = m { 2 } else { 3 }
```

```warnings
'Red' is taken by an earlier branch: this one never runs
'Red' is taken by an earlier branch: this one never runs
```

## An exported function that takes a many-pointer

The host can give a `[*]T` any address and no length (reference 7.2). A function that is not exported, a result, and any other pointer or slice are not warned of.

```ents
export memory

export func at(p: [*]u32, q: [*]mut u8, i: u32) -> u32 => p[i] + q[i]
export func ends(p: [*]u32, xs: []u32, one: *u32, four: *[4]u32) -> [*]u32 => inside(p)
func inside(p: [*]u32) -> [*]u32 => p
```

```warnings
exported function parameter 'p' uses [*] many-pointer — consider []u32 slice for a safe API
exported function parameter 'q' uses [*] many-pointer — consider []mut u8 slice for a safe API
exported function parameter 'p' uses [*] many-pointer — consider []u32 slice for a safe API
```

## A name of a file that is not there

A file that is checked without the files it imports is checked as far as its imports write what they import (reference 7.1). One that imports a name alone, a generic type or a `def` lists no errors, and says so.

```ents
import "./words" ("word_count" "longest")

export func f(text: []u8) -> u32 => word_count(text) + longest(text)
```

```warnings
imported names are resolved only when the program is checked
```

```ents
import "./words" ("word_count" func word_count(text: []u8) -> u32)

export func f(text: []u8) -> u32 => word_count(text)
```

```warnings
```

## A warning in a generic

It is said once, where the generic is declared, however many instances it has. The enum is taken apart in the same way in each of them.

```ents known-bug=#975
enum Light { Red, Yellow, Green }

func pick(comptime T: int, l: Light, x: T) -> T => if let Red = l { x } elif let Red = l { 1 } else { 2 }
export func f(l: Light, a: u32, b: u8) -> u32 => pick(l, a) + pick(l, b)
```

```warnings
'Red' is taken by an earlier branch: this one never runs
```

Nothing has to instantiate it.

```ents known-bug=#975
export func clear(comptime T: type, ps: *mut [4](T, T), v: T) {
  let s = ps[0]
  s.0 = v
}
```

```warnings
's' is a copy of ps[0], and what is written to it is never read: to change it in memory, write let s = &ps[0]
```

## A warning beside an error

The command line prints no warning where there is an error; an editor shows both. A name in what is refused is a use of it all the same.

```ents known-bug=#976
func helper() -> u32 => 1
export func f() -> u32 => missing(helper())
```

```errors
unknown identifier 'missing'
```

```warnings
```

One that is written nowhere else is unused.

```ents
func spare() -> u32 => 1
export func f() -> u32 => missing()
```

```errors
unknown identifier 'missing'
```

```warnings
'spare' is never used
```

<!-- spec:end -->
