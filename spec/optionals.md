# Optionals

Optional types and `none` (reference 2.5, Optional Types). Only a pointer and a slice have a none. The first half of the page is what is refused where nothing has one, and the second what a none is, what resolves an optional, and the indexes and ranges that `if let` and `??` test. The page is one compile region: each module is checked, its `errors` block is what the compiler says, and its tests run.

<!-- spec:begin compile -->

## Only a pointer or a slice has a none

`?` is written before a pointer, a slice or a name. A name that names a number is no optional.

```ents
type Count = u32
func f(c: ?Count) -> u32 => 1
```

```errors
cannot make Count optional: only a pointer or a slice has a none
```

Neither is one that names a struct, an enum or an array.

```ents
type P = (x: i32, y: i32)
enum Color { Red, Blue }
type A = [2]u8
func f(c: ?P, d: ?Color, e: ?A) -> u32 => 1
```

```errors
cannot make P optional: only a pointer or a slice has a none
cannot make Color optional: only a pointer or a slice has a none
cannot make A optional: only a pointer or a slice has a none
```

A name of what is an optional already is that optional, a brand of one as well.

```ents
type Maybe = ?*u8
type Again = ?Maybe
type Line = brand ?[]u8
type Row = (left: Line, right: ?Line)
data rows: *[2]Row = [("ab", none), (none, "cde")]
data byte: *u8 = 7
func read(p: Again) -> u8 => if let q = p { q.* } else { 0 }
func len(l: ?Line) -> u32 => if let s = l { s.len } else { 0 }
test "one none" {
  assert read(byte) == 7 && read(none) == 0
  assert len(rows[0].left) == 2 && len(rows[0].right) == 0 && len(rows[1].right) == 3
  assert rows[1].left == none
}
```

A name that names no type says that, and no more.

```ents
func f(g: ?Missing) -> u32 => 1
```

```errors
unknown type 'Missing'
```

It is said wherever a type is written: a field, a payload, a name for the type, a global, a `let`, a result.

```ents
type Count = u32
type P = (a: ?Count, b: u32)
```

```errors
cannot make Count optional: only a pointer or a slice has a none
```

```ents
type Count = u32
enum Color { Red, Grey(l: ?Count) }
```

```errors
cannot make Count optional: only a pointer or a slice has a none
```

```ents
type Count = u32
type Q = ?Count
```

```errors
cannot make Count optional: only a pointer or a slice has a none
```

```ents
type Count = u32
global g: ?Count = 1
```

```errors
cannot make Count optional: only a pointer or a slice has a none
```

```ents
type Count = u32
func f() {
  let x: ?Count = 1
}
func h() -> ?Count => 1
```

```errors
cannot make Count optional: only a pointer or a slice has a none
cannot make Count optional: only a pointer or a slice has a none
```

So it is in a cast and in `sizeof`.

```ents
type Count = u32
func g(x: u32) -> u32 => x as ?Count
func h(x: u32) -> u32 => sizeof(?Count)
```

```errors
cannot make Count optional: only a pointer or a slice has a none
cannot make Count optional: only a pointer or a slice has a none
```

A type that names itself as an optional is no pointer either.

```ents
type R = ?R
```

```errors
cannot make R optional: only a pointer or a slice has a none
```

Anything else after `?` is a syntax error.

```ents
func f(a: ?u32) -> u32 => 1
```

```errors
Line 1, col 12
```

```ents
func f(a: ?[4]u8) -> u32 => 1
```

```errors
Line 1, col 12
```

```ents
func f(a: ?(u32, u32)) -> u32 => 1
```

```errors
Line 1, col 12
```

## None takes its type from where it is used

`none` given to a place that is no optional is refused: a result, a `let`, an assignment, a `return ... when`.

```ents
func d() -> u32 => none
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

```ents
func e(x: u32) -> u32 {
  let y: u32 = none
  x = none
  return none when x == 1
  return 0
}
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

It is said where the `none` is, inside its parentheses.

```ents
func q() -> u32 => (none)
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

So is one given to a global, an argument, a field of a struct and a field of a payload. An argument and a field say which.

```ents
global g: u32 = none
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

```ents
func take(n: u32) -> u32 => n
func a() -> u32 => take(none)
```

```errors
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

A method call's receiver is the first argument of the call it stands for, and a `none` there is refused as that argument is (#899). The other arguments are then looked at by themselves, and their number is not counted.

```ents
enum Dir { North, South }
func twice(n: u32) -> u32 => n * 2
func turned(d: Dir) -> u32 => 1
func both(n: u32, m: u32) -> u32 => n * m
func a() -> u32 => none.twice()
func b() -> u32 => (none).twice()
func c() -> u32 => none.turned()
func d() -> u32 => none.twice(1)
func e() -> u32 => none.both(none)
```

```errors
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to Dir: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

Where the name after the dot is no function of the module that takes an argument, the `none` has nothing to take a type from: a builtin, a name nothing declares, a function of no parameters, a function that a variable hides.

```ents
func zero() -> u32 => 1
func twice(n: u32) -> u32 => n * 2
func a() -> u32 => none.abs()
func b() -> u32 => none.nope()
func c() -> u32 => none.zero()
func d(twice: u32) -> u32 => none.twice()
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

```ents
type P = (x: i32, y: i32)
func b() -> P => P(none, 1)
```

```errors
field x: cannot assign none to i32: only an optional (?*T, ?[]T) has a none
```

```ents
enum Color { Red, Grey(l: u8) }
func c() -> Color => Grey(none)
```

```errors
field l: cannot assign none to u8: only an optional (?*T, ?[]T) has a none
```

A place of a name says the name.

```ents
type Count = u32
func d() -> Count => none
func e() -> bool => none
func f() -> f64 => none
```

```errors
cannot assign none to Count: only an optional (?*T, ?[]T) has a none
cannot assign none to bool: only an optional (?*T, ?[]T) has a none
cannot assign none to f64: only an optional (?*T, ?[]T) has a none
```

A function of several results gives them as one value, and a `none` is none of it.

```ents
func f(c: bool) -> (a: u32, b: u32) {
  return none when c
  return (1, 2)
}
func g() -> (a: u32, b: u32) => none
```

```errors
cannot assign none to (a: u32, b: u32): only an optional (?*T, ?[]T) has a none
cannot assign none to (a: u32, b: u32): only an optional (?*T, ?[]T) has a none
```

A type written on the `none` is the place it is given to.

```ents
func f() -> u32 {
  let x: u32 = (none: u32)
  return x
}
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

A compound assignment gives its right side to the variable's type.

```ents
func g(x: u32) -> u32 {
  x += none
  return x
}
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

`none as T` gives the none its type, which has to be an optional. `to` converts a number, and none has none.

```ents
func e() -> u32 => none as u32
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

```ents
func j() -> u32 => none to u32
func k() -> u32 => none within u32
func l() -> f32 => none asbits f32
```

```errors
none has no numeric value for 'to'
none has no numeric value for 'within'
none has no numeric value for 'asbits'
```

```ents
func k() -> u32 => none as Missing
```

```errors
unknown type 'Missing'
```

A `none` with nothing to give it a type has none: the value of a `let`, a global or a `def` that writes no type.

```ents
func e() {
  let x = none
}
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

```ents
global h = none
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

```ents
def d = none
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

```ents
func f() -> u32 {
  let (x, y) = none
  return 0
}
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

An operand of an operator gives it no type, and neither does a condition or a statement.

```ents
func j() -> u32 => none + 1
func f() -> u32 => -none
func h() -> bool => !none
func i() -> bool => none && true
func k(x: u32) -> bool => x < none
func l(x: u32) -> bool => none >= x
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

```ents
func g() { if none { } }
func m() { assert none }
func w() { while none { } }
func k() { none }
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

Nor does a loop's count, a member, an index, a call or a builtin.

```ents
func f() { for i in none { } }
func k() -> u32 => none.x
func l() -> u32 => none[0]
func n() -> u32 => min(none, 1)
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

`none` is a keyword, and no name.

```ents
func f() -> u32 {
  let none = 1
  return none
}
```

```errors
'none' is a keyword: choose another name
```

## What is no optional is never none

`x == none` and `x != none` ask whether an optional is none. A value of another type is never none, and the comparison says so.

```ents
func g(a: u32) -> bool => a == none
```

```errors
'==' cannot be applied to u32 and none: u32 is no optional, and is never none
```

```ents
func f(x: u32) -> bool => x != none
func g(x: bool) -> bool => none != x
func h(x: (u32, u32)) -> bool => x == none
```

```errors
'!=' cannot be applied to u32 and none: u32 is no optional, and is never none
'!=' cannot be applied to none and bool: bool is no optional, and is never none
'==' cannot be applied to (u32, u32) and none: (u32, u32) is no optional, and is never none
```

```ents
type Count = u32
enum Color { Red, Grey(l: u8) }
func i(c: Count) -> bool => c == none
func a(c: Color) -> bool => c == none
```

```errors
'==' cannot be applied to Count and none: Count is no optional, and is never none
'==' cannot be applied to Color and none: Color is no optional, and is never none
```

The comparison is refused wherever it is written: a condition, an operand of `&&`, an operand of `!`.

```ents
func f(x: u32) -> u32 => if x == none { 1 } else { 2 }
func g(x: u32) -> bool => x == none && x != none
func h(x: u32) -> bool => !(x == none)
```

```errors
'==' cannot be applied to u32 and none: u32 is no optional, and is never none
'==' cannot be applied to u32 and none: u32 is no optional, and is never none
'!=' cannot be applied to u32 and none: u32 is no optional, and is never none
'==' cannot be applied to u32 and none: u32 is no optional, and is never none
```

A constant is none either.

```ents
func n() -> bool => 1 == none
func o() -> bool => 1.5 != none
```

```errors
'==' cannot be applied to int(1) and none: int(1) is no optional, and is never none
'!=' cannot be applied to float(1.5) and none: float(1.5) is no optional, and is never none
```

Two nones compare nothing.

```ents
func a() -> bool => none == none
func p() -> bool => (none) == (none)
func n() { assert none == none }
```

```errors
none == none compares nothing: compare an optional with none
none == none compares nothing: compare an optional with none
none == none compares nothing: compare an optional with none
```

A side that is refused says its own error, and the comparison no more.

```ents
func m(x: u32) -> bool => missing == none
```

```errors
unknown identifier 'missing'
```

## `??` and `if let` resolve an optional

`x ?? y` is the value of an optional `x`, or `y` where it is none. An `x` that is no optional has nothing to resolve.

```ents
func h(a: u32) -> u32 => a ?? 1
```

```errors
?? requires an optional expression or bounds-checked index
```

```ents
func b(x: bool) -> bool => x ?? true
func d(x: f64) -> f64 => 1.5 ?? x
enum Color { Red, Grey(l: u8) }
func e(c: Color) -> Color => c ?? Red
```

```errors
?? requires an optional expression or bounds-checked index
?? requires an optional expression or bounds-checked index
?? requires an optional expression or bounds-checked index
```

The fallback is held to the type of `x`.

```ents
func f(x: u32) -> u32 => x ?? none
```

```errors
?? requires an optional expression or bounds-checked index
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

```ents
func c(x: (u32, u32)) -> (u32, u32) => x ?? 1
```

```errors
?? requires an optional expression or bounds-checked index
cannot assign int(1) to (u32, u32)
```

Each side says what is wrong in it.

```ents
func k(x: u32) -> u32 => x ?? missing
func l(x: u32) -> u32 => missing ?? x
```

```errors
?? requires an optional expression or bounds-checked index
unknown identifier 'missing'
unknown identifier 'missing'
```

Once that is said, `x ?? y` is `x`.

```ents
func c(x: (u32, u32)) -> u32 => x ?? (1, 2)
func a(x: u32, y: u32) -> u32 => (x ?? y) ?? 1
```

```errors
?? requires an optional expression or bounds-checked index
cannot assign (u32, u32) to u32
?? requires an optional expression or bounds-checked index
?? requires an optional expression or bounds-checked index
```

```ents
enum Color { Red, Grey(l: u8) }
func d(c: Color) -> u32 => if let x = c ?? Red { 1 } else { 2 }
```

```errors
?? requires an optional expression or bounds-checked index
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = ...
```

```ents
func f(x: u32) -> u32 {
  let y = x ?? 0
  let z: u64 = x ?? 0
  return y
}
```

```errors
?? requires an optional expression or bounds-checked index
?? requires an optional expression or bounds-checked index
```

`??` takes one fallback: a second one is a syntax error.

```ents
func a(x: u32, y: u32) -> u32 => x ?? y ?? 1
```

```errors
Line 1, col 41
```

A `none` on its left has no type.

```ents
func i(a: u32) -> u32 => none ?? a
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

`if let name = value` gives the plain value of an optional, and a value that is no optional has none to give.

```ents
func f(x: u32) -> u32 {
  if let v = x { return v }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index
```

```ents
func f() -> u32 {
  if let v = none { return 1 }
  return 0
}
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

## None beside other values

A `none` in a literal or in a branch has no say in the type: it takes the one the other values settle on.

```ents
data one = [7:u8]
func pick(c: bool, p: ?*u8) -> ?*u8 => if c { none } else { p }
func second(c: bool, d: bool, p: *u8) -> ?*u8 => if c { none } elif d { p } else { none }
func parts(p: *u8) -> (?*u8, u32) {
  let t: (?*u8, u32) = (none, 1)
  return if t.0 == none { (p, 2) } else { (none, 3) }
}
test "a none takes the type beside it" {
  let row: [3]?*u8 = [none, &one[0], none]
  assert row[0] == none && row[1] != none && row[2] == none
  assert pick(true, &one[0]) == none && pick(false, &one[0]) == &one[0]
  assert second(false, false, &one[0]) == none
  let (p, n) = parts(&one[0])
  assert p != none && n == 2
}
```

Where every value is a none, nothing gives them a type, and each is told.

```ents
func a(c: bool) -> bool {
  let v = if c { none } else { none }
  return true
}
func b() -> u32 {
  let v = [none, none]
  return v.len
}
func d(c: bool) -> bool => (if c { none } else { none }) == none
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

The other values have to be of a type that has a none.

```ents
func a(c: bool, x: u32) -> u32 {
  let v = if c { none } else { x }
  return 1
}
func b(p: *u8) -> ?*u8 {
  let v = [none, p]
  return v[0]
}
```

```errors
cannot assign none to u32: only an optional (?*T, ?[]T) has a none
cannot assign none to *u8: only an optional (?*T, ?[]T) has a none
```

## What a comparison resolves

`x != none` gives a variable its plain type where it holds. It is the variable that is compared: a copy made before is an optional still, and one made after is not.

```ents
type Node = (value: u32, next: ?*Node)
func before(p: ?*Node) -> u32 {
  let q = p
  assert p != none
  return q.value
}
func after(p: ?*Node) -> u32 {
  assert p != none
  let q = p
  return q.value
}
func given(s: *Node) -> u32 {
  let q: ?*Node = s
  return q.value
}
```

```errors
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first
```

It holds in the branch, after a branch that leaves, and in what follows it in a condition.

```ents
type Node = (value: u32, next: ?*Node)
data last: *Node = (3, none)
data first: *Node = (2, last)
func branch(p: ?*Node) -> u32 {
  if p != none { return p.value }
  return 0
}
func leaves(p: ?*Node) -> u32 {
  if p == none { return 0 }
  return p.value
}
func condition(p: ?*Node) -> bool => p == none || p.value > 2
func negated(p: ?*Node) -> u32 {
  assert !(p == none)
  return p.value
}
func total(list: ?*Node) -> u32 {
  let sum: u32 = 0
  let at = list
  while at != none {
    sum += at.value
    at = at.next
  }
  return sum
}
test "each is resolved" {
  assert branch(first) == 2 && branch(none) == 0
  assert leaves(first) == 2 && leaves(none) == 0
  assert condition(none) && condition(last) && !condition(first)
  assert negated(last) == 3
  assert total(first) == 5 && total(none) == 0
}
```

What each branch of an `if` resolves by itself is not resolved after it.

```ents
func either(p: ?*u8, c: bool) -> u8 {
  if c { assert p != none } else { return 0 when p == none }
  return p.*
}
```

```errors
cannot dereference ?*u8: it may be none — resolve it with 'if let' or '??' first
```

A write of the variable ends it, and so does a loop that writes it, for all of the loop and after it. Another part of the same variable is another variable.

```ents
type Node = (value: u32, next: ?*Node)
func written(p: ?*Node) -> u32 {
  assert p != none
  p = p.next
  return p.value
}
func looped(p: ?*Node) -> u32 {
  assert p != none
  for i in 3 {
    let v = p.value
    p = none
  }
  return 1
}
func passed(p: ?*Node) -> u32 {
  let sum: u32 = 0
  while p != none {
    sum += p.value
    p = p.next
    sum += p.value
  }
  return sum
}
func parts(p: ?*Node, q: ?*Node) -> u32 {
  let t = [p, q]
  assert t[0] != none && t[1] != none
  t[1] = none
  return t[0].value + t[1].value
}
```

```errors
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 'p' was compared with none, but 'p' is assigned on line 4: compare it again before this
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 'p' was compared with none, but the loop on line 9 assigns 'p': compare it again before this
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 'p' was compared with none, but 'p' is assigned on line 19: compare it again before this
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 't[1]' was compared with none, but 't[1]' is assigned on line 27: compare it again before this
```

A nested function takes the variable as it is where the function is declared, if nothing writes the variable before a call.

```ents
type Node = (value: u32, next: ?*Node)
func kept(p: ?*Node) -> u32 {
  assert p != none
  func inner() -> u32 => p.value
  return inner()
}
func declared_before(p: ?*Node) -> u32 {
  func inner() -> u32 => p.value
  assert p != none
  return inner()
}
func written_after(p: ?*Node) -> u32 {
  assert p != none
  func inner() -> u32 => p.value
  p = none
  return inner()
}
func cleared(p: ?*Node) -> u32 {
  func clear() { p = none }
  assert p != none
  clear()
  return p.value
}
```

```errors
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. 'p' was compared with none, but 'p' is assigned on line 21: compare it again before this
```

A place in memory and a global are not resolved by a comparison, since a call or a store may change them. A copy of either is.

```ents
type Node = (value: u32, next: ?*Node)
global head: ?*Node = none
func field(p: *Node) -> u32 {
  assert p.next != none
  return p.next.value
}
func shared() -> u32 {
  if head != none { return head.value }
  return 0
}
func copied(p: *Node) -> u32 {
  let next = p.next
  assert next != none
  return next.value
}
```

```errors
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. A comparison with none doesn't resolve p.next, a place in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison, and compare that
cannot use .value on ?*Node: it may be none — resolve it with 'if let' or '??' first. A comparison with none doesn't resolve head, a global, since a call could change it: copy it to a local before the comparison, and compare that
```

A comparison is of the variable that it names, and of no other that holds the same. So a struct or an array that has an optional keeps its type where it is read whole, and the optional in a copy of it is compared by itself, whichever of the two was compared before.

```ents
type Row = (id: u32, name: ?[]u8)
func original(row: Row) -> u32 {
  let copy = row
  if copy.name != none { return row.name.len }
  return 0
}
func copied(row: Row) -> u32 {
  if row.name == none { return 0 }
  let copy = row
  return copy.name.len
}
func elements(all: [2]?*u8) -> u8 {
  let copy = all
  if all[1] != none { return copy[1].* }
  return 0
}
func read_twice(at: *Row) -> u32 {
  let first = at.*
  let second = at.*
  if first.name != none { return second.name.len }
  return 0
}
func given(a: Row, b: Row) -> u32 {
  a = b
  if a.name != none { return b.name.len }
  return 0
}
```

```errors
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot dereference ?*u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
```

```ents
type Row = (id: u32, name: ?[]u8)
func both(row: Row) -> u32 {
  let copy = row
  if copy.name != none && row.name != none { return copy.name.len + row.name.len }
  return copy.id
}
test "each is compared" { assert both((1, "abc")) == 6 && both((7, none)) == 7 }
```

The body of a `while let` that always leaves the loop runs once, so what it writes is written after all that comes before it there.

```ents
data cells = [1:u8, 2, 3]
func once(o: ?*u8, p: ?*u8) -> u8 {
  let sum: u8 = 0
  if o != none {
    while let v = p {
      sum += o.* + v.*
      o = none
      break
    }
  }
  return sum
}
func again(o: ?*u8, p: ?*u8, c: bool) -> u8 {
  let sum: u8 = 0
  if o != none {
    while let v = p {
      sum += o.* + v.*
      continue when c
      o = none
      p = none
    }
  }
  return sum
}
```

```errors
cannot dereference ?*u8: it may be none — resolve it with 'if let' or '??' first. 'o' was compared with none, but the loop on line 16 assigns 'o': compare it again before this
```

An `if let` on what a comparison resolved always takes its first branch, and the others are left out of the module, with all they hold.

```ents
enum Shade { Plain, Tint(amount: u32), Both(a: u32, b: u32) }
data tint: *Shade = Tint(3)
data letters = "abcd"
func pick(p: ?*u8, shade: *Shade, at: *[2]u32, x: u32) -> u8 {
  return 0 when p == none
  if let q = p { return q.* } elif let Tint(amount) = shade.* {
    return letters[amount + at[1]] when amount + at[1] < 4
  } else {
    let held = shade.*
    if let Both(a, b) = held { return (a + b) to u8 }
  }
  return 1
}
test "resolved" { assert pick(&letters[1], tint, &[1, 0], 0) == 'b' && pick(none, tint, &[1, 0], 0) == 0 }
```

## Two optionals compared

Two optional slices are equal where both are none, or where they are one slice, address and length. A plain slice compares with an optional one as one that is there.

```ents
data primes = [2:u32, 3, 5, 7]
func same(a: ?[]u32, b: ?[]u32) -> bool => a == b
func other(a: []u32, b: ?[]u32) -> bool => a != b
test "equal" {
  assert same(none, none) && !same(primes, none) && !same(none, primes)
  assert same(primes, primes) && !same(primes, primes[..2]) && !same(primes[..2], primes[1..3])
  assert !other(primes, primes) && other(primes, none) && other(primes[1..], primes)
}
```

The left one is read before the right one runs, and a tested range is one that is none where it does not fit.

```ents
data primes = [2:u32, 3, 5, 7]
global last: ?[]u32 = none
func moved(a: ?[]u32) -> bool {
  func next() -> ?[]u32 {
    a = none
    return primes[1..]
  }
  return a == next()
}
func tail(a: ?[]u32, i: u32) -> bool => a == primes[i..]
func seen(a: ?[]u32) -> bool {
  let same = a == last
  last = a
  return same
}
test "in turn" {
  assert moved(primes[1..]) && !moved(primes)
  assert tail(none, 9) && tail(primes[2..], 2) && !tail(primes[..2], 2)
  assert seen(none) && !seen(primes) && seen(primes) && !seen(none)
}
```

What they compute is held once, and a `none` with a length beside it, which a host may give, is none.

```ents
func same(a: ?[]u8, b: ?[]u8) -> bool => a == b
func apart(a: ?[]u8, b: ?[]u8) -> bool => a != b
```

```wat
(func $same (param $a_ptr i32) (param $a_len i32) (param $b_ptr i32) (param $b_len i32) (result i32)
  (local $__tmp_0 i32) (local $__tmp_1 i32)
  (block (result i32)
    (block (result i32 i32) (local.get $a_ptr) (local.get $a_len))
    (local.set $__tmp_1)
    (local.set $__tmp_0)
    (i32.and
      (i32.eq (local.get $__tmp_0) (local.get $b_ptr))
      (i32.or (i32.eqz (local.get $__tmp_0)) (i32.eq (local.get $__tmp_1) (local.get $b_len))))))
(func $apart (param $a_ptr i32) (param $a_len i32) (param $b_ptr i32) (param $b_len i32) (result i32)
  (local $__tmp_0 i32) (local $__tmp_1 i32)
  (i32.eqz (block (result i32)
    (block (result i32 i32) (local.get $a_ptr) (local.get $a_len))
    (local.set $__tmp_1)
    (local.set $__tmp_0)
    (i32.and
      (i32.eq (local.get $__tmp_0) (local.get $b_ptr))
      (i32.or (i32.eqz (local.get $__tmp_0)) (i32.eq (local.get $__tmp_1) (local.get $b_len)))))))
```

Two slices that are both none are equal, whatever is in the register of the length: a host or a cast may leave a number there.

```ents
data raw = mut [0:u32, 5]
func equal(a: ?[]u8, b: ?[]u8) -> bool => a == b
test "none with a length" {
  let p = (&raw[0]) as *?[]u8
  let a = p.*
  assert a == none && equal(a, none) && equal(none, a)
}
```

What is compared of a copy is said of the copy alone.

```ents
func f(o: ?[]u8, i: u32) -> u8 {
  let q = o
  if q != none && i < q.len && o != none { return o[i] }
  return 0
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## An index and a range that are tested

`if let` and `??` test an index that nothing proves, a range, and the address of an element. Nothing is known of the index in the branch: the value of an `if let` is no condition.

```ents
data cells = mut [1:u8, 2, 3]
func at(i: u32) -> u8 => if let v = cells[i] { v } else { 9 }
func or(i: u32) -> u8 => cells[i] ?? (cells[i - 1] ?? 7)
func put(i: u32) -> bool {
  if let p = &cells[i] {
    p.* = 5
    return true
  }
  return false
}
func sum(from: u32, end: u32) -> u32 {
  let total: u32 = 0
  if let part = cells[from..end] {
    for v in part { total += v }
  } else {
    return 100
  }
  return total
}
func held(from: u32) -> u32 {
  let rest = cells[from..]
  return (rest ?? cells[..1]).len
}
func walk() -> u32 {
  let i: u32 = 0
  let total: u32 = 0
  while let v = cells[i] {
    total += v
    i += 1
  }
  return total
}
test "each is tested where it runs" {
  assert at(2) == 3 && at(3) == 9
  assert or(1) == 2 && or(3) == 3 && or(4) == 7
  assert sum(1, 3) == 5 && sum(2, 2) == 0 && sum(2, 1) == 100 && sum(0, 4) == 100
  assert held(1) == 2 && held(3) == 0 && held(4) == 1
  assert walk() == 6
  assert !put(3) && put(0) && cells[0] == 5
}
```

```ents
data cells = [1:u8, 2, 3]
func f(i: u32) -> u8 {
  if let v = cells[i] { return cells[i] }
  return 0
}
```

```errors
runtime index on *[3]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

An element of optionals is there where its index is in range and it is not none.

```ents
data one = [7:u8]
data row: *[2]?*u8 = [none, &one[0]]
func f(i: u32) -> u8 {
  if let p = row[i] { return p.* }
  return 1
}
func g(i: u32) -> u8 => (row[i] ?? &one[0]).*
test "both are asked" {
  assert f(0) == 1 && f(1) == 7 && f(2) == 1
  assert g(0) == 7 && g(1) == 7 && g(2) == 7
}
```

A range that fits is there, also where it is empty and its slice is one that lies at address 0. So its address is not 0 wherever it is read as an optional.

```ents
data raw = mut [0:u32, 0]
func bound(a: u32, s: []u32) -> u32 {
  if let q = s[..a] {
    let o: ?[]u32 = q
    return if o == none { 1 } else { 2 }
  }
  return 0
}
func kept(a: u32, s: []u32) -> u32 {
  let q = s[..a]
  return if q == none { 1 } else { 2 }
}
func fallen(a: u32, s: []u32) -> u32 {
  let q: ?[]u32 = s[..a] ?? s
  return if q == none { 1 } else { 2 }
}
test "an empty slice at address 0" {
  let e = ((&raw[0]) as *[]u32).*
  assert e.len == 0
  assert bound(0, e) == 2 && bound(1, e) == 0
  assert kept(0, e) == 2 && kept(1, e) == 1
  assert fallen(0, e) == 2 && fallen(1, e) == 1
}
```

```ents
data xs = mut [1:u8, 2, 3, 4]
func rest(a: u32, s: []u8) -> u32 => (s[a..] ?? s).len
func next(s: []u8) -> u32 => (s[1..] ?? s).len
test "the rest of a slice, or all of it" {
  assert rest(1, xs) == 3 && rest(3, xs) == 1 && rest(4, xs) == 0 && rest(9, xs) == 4
  assert next(xs) == 3 && next(xs[..1]) == 0 && next(xs[..0]) == 0
}
```

## What is bound is read once

An `if let` and a `??` read what they test where they stand, once. What the branch or the fallback then does to the index, to the slice or to the variable does not reach the value that was read.

```ents
data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36]
func index(i: u32) -> u32 {
  if let y = primes[i] {
    i = 100
    return y
  }
  return i
}
func slice(s: []u32, i: u32) -> u32 {
  if let y = s[i] {
    s = squares
    return y * 10 + s.len
  }
  return 0
}
func range(a: u32, b: u32) -> u32 {
  if let r = primes[a..b] {
    (a, b) = (90, 0)
    let sum: u32 = 0
    for v in r { sum += v }
    return sum
  }
  return 0
}
test "a tested index and a tested range" {
  assert index(1) == 3 && index(4) == 4
  assert slice(primes, 3) == 76 && slice(primes[..2], 3) == 0
  assert range(1, 3) == 8 && range(3, 1) == 0
}
```

```ents
data counts = mut [10:u32, 20, 30, 40]
func bump(s: []mut u32, i: u32) -> u32 {
  if let y = &s[i] {
    s = counts[..1]
    i = 0
    y.* += 1
    return y.*
  }
  return 0
}
func replaced(i: u32) -> u32 {
  if let y = counts[i] {
    counts[i & 3] = 99
    return y
  }
  return 0
}
test "an address, and a write to the element" {
  assert bump(counts, 1) == 21 && counts[1] == 21
  assert replaced(0) == 10 && counts[0] == 99
}
```

```ents
data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36]
func sum(s: ?[]u32) -> u32 {
  let sum: u32 = 0
  if let r = s {
    for v in r {
      s = none
      sum += v
    }
    sum += r.len
  }
  return sum
}
func either(s: ?[]u32) -> u32 {
  let sum: u32 = 0
  for v in s ?? primes {
    s = squares
    sum += v
  }
  return sum
}
test "a loop over an optional's slice" {
  assert sum(primes) == 21 && sum(none) == 0
  assert either(none) == 17 && either(squares[..2]) == 5
}
```

```ents
data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36]
func index(i: u32) -> u32 {
  let y = primes[i] ?? if i > 8 {
    i = 1
    100
  } else { 0 }
  return y + i
}
func slice(s: []u32, i: u32) -> u32 {
  let y = s[i] ?? if s.len > 0 {
    s = squares
    5
  } else { 6 }
  return y * 100 + s.len
}
func pointer(p: ?*u32) -> u32 {
  let five = &primes[2]
  let q = p ?? if primes[0] == 2 {
    p = &primes[1]
    five
  } else { &primes[3] }
  return q.* * 10 + if let r = p { r.* } else { 0 }
}
test "a fallback that writes what the left side read" {
  assert index(0) == 2 && index(9) == 101 && index(4) == 4
  assert slice(primes[..2], 1) == 302 && slice(primes[..2], 2) == 506 && slice(primes[..0], 0) == 600
  assert pointer(none) == 53 && pointer(&primes[0]) == 22
}
```

```ents
data names: *mut [3]?[]u8 = mut ["ab", none, "cde"]
func take(k: u32#3) -> u32 {
  if let s = names[k] {
    names[k] = none
    return s.len
  }
  names[k] = "wxyz"
  return 9
}
test "one in memory" { assert take(2) == 3 && take(2) == 9 && take(2) == 4 && take(1) == 9 }
```

```ents
data primes = [2:u32, 3, 5, 7]
func total(i: u32) -> u32 {
  let sum: u32 = 0
  while let y = primes[i] {
    i += 1
    sum += y
  }
  return sum * 10 + i
}
func down(p: ?*u32) -> u32 {
  let n: u32 = 0
  let sum: u32 = 0
  while let q = p {
    p = if n < 2 { &primes[n] } else { none }
    n += 1
    sum += q.*
  }
  return sum
}
test "while let reads again at each pass" {
  assert total(1) == 154 && total(4) == 4
  assert down(&primes[3]) == 12 && down(none) == 0
}
```

An assignment that a part of its value leaves leaves an optional what it was, and none that was ruled out before stays ruled out only where nothing was assigned.

```ents
data primes = [2:u32, 3, 5, 7]
func pointer(p: ?*u32, c: bool) -> u32 {
  loop {
    p = if c { break } else { none }
    break
  }
  return if let q = p { q.* } else { 9 }
}
func slice(s: ?[]u32, c: bool) -> u32 {
  loop {
    s = if c { break } else { primes[1..] }
    break
  }
  return if let r = s { r.len } else { 9 }
}
test "it is what it was" {
  assert pointer(&primes[1], true) == 3 && pointer(&primes[1], false) == 9
  assert slice(none, true) == 9 && slice(none, false) == 3 && slice(primes[..2], true) == 2
}
```

```ents
func f(p: ?*u32, c: bool) -> u32 {
  return 0 when p == none
  do { p = if c { break } else { none } }
  return p.*
}
```

```errors
cannot dereference ?*u32: it may be none
```

## Where every branch leaves an optional's place

An `if` whose branches all leave gives no value, so it stands where an optional goes, and where what `??` falls back to does.

```ents
data primes = [2:u32, 3, 5, 7]
func pointer(c: bool) -> ?*u32 {
  let p: ?*u32 = if c { return none } else { return &primes[1] }
  return p
}
func slice(c: bool) -> ?[]u32 {
  return if c { return none } else { return primes[1..] }
}
func fallback(p: ?*u32, c: bool) -> u32 {
  let q = p ?? if c { return 1 } else { return 9 }
  return q.*
}
func none_is_set(n: u32) -> u32 {
  let p: ?*u32 = &primes[2]
  for i in n { p = if i == 1 { break } else { continue } }
  return if let q = p { q.* } else { 0 }
}
test "each leaves" {
  assert pointer(true) == none && (pointer(false) ?? &primes[0]).* == 3
  assert slice(true) == none && (slice(false) ?? primes[..1]).len == 3
  assert fallback(&primes[3], true) == 7 && fallback(none, true) == 1 && fallback(none, false) == 9
  assert none_is_set(4) == 5
}
```

## What an optional is not

An operator, an index, a loop and a field have to have the value resolved first. An assignment with an operator says what it is of as it is written.

```ents
func f(p: ?*u8, s: ?[]u8, q: ?[*]u8) -> u32 {
  let a = p.*
  let b = s[0]
  let c = s.len
  for v in s { }
  let d = q + 1
  p += 1
  s += 1
  return 0
}
```

```errors
cannot dereference ?*u8: it may be none — resolve it with 'if let' or '??' first
cannot index ?[]u8: it may be none — resolve it with 'if let' or '??' first
index 0 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot iterate over ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use '+' on ?[*]u8: it may be none — resolve it with 'if let' or '??' first
cannot use '+=' on ?*u8: it may be none — resolve it with 'if let' or '??' first
'+=' cannot be applied to ?*u8 and int(1): only a many-pointer moves (cast it, as [*]u8)
cannot use '+=' on ?[]u8: it may be none — resolve it with 'if let' or '??' first
'+=' cannot be applied to ?[]u8 and int(1)
```

A part of an optional slice is not written either before it is known that there is one. A comparison says so of a variable, and of a part of one, as where it is read.

```ents
func shorter(s: ?[]u8) -> u32 {
  if s == none { return 99 }
  s.len -= 1
  return s.len
}

func moved(row: (id: u32, name: ?[]u8)) -> u8 {
  if row.name != none {
    row.name.ptr = "xyz"
    if let name = row.name { return name[2] ?? 0 }
  }
  return 1
}

test "a part of a slice that is there" {
  assert shorter("abc") == 2 && shorter(none) == 99
  assert moved((1, "abc")) == 'z' && moved((1, none)) == 1
}
```

```ents
global kept: ?[]u8 = none

func f(s: ?[]u8, r: ?[]u8, row: (id: u32, name: ?[]u8), at: *mut ?[]u8) {
  s.len = 2
  row.name.ptr = "xyz"
  kept.len = 2
  at.*.len = 2
  if s != none {
    s = r
    s.len += 1
  }
  if r != none {
    r.ptr = "xyz"
    r.len = 3
  }
}
```

```errors
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .ptr on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first. 's' was compared with none, but 's' is assigned on line 9: compare it again before this
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first. 'r' was compared with none, but 'r.ptr' is assigned on line 13: compare it again before this
```

Through a pointer to it, it is the same place: `p.len` is the length of what `p` points to, which may be none. It is neither read nor written without a check.

```ents known-bug=#953
type Row = (name: ?[]u8)
func size(p: *?[]u8) -> u32 => p.len
func grow(p: *mut ?[]u8) { p.len = 3 }
func moved(p: *mut ?[]u8, to_: [*]u8) { p.ptr = to_ }
func named(r: *Row) -> *u8 => r.name.ptr as *u8
```

```errors
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .ptr on ?[]u8: it may be none — resolve it with 'if let' or '??' first
cannot use .ptr on ?[]u8: it may be none — resolve it with 'if let' or '??' first
```

## None as data

`none` is the value of data that is an optional, as of any place of one, and what is worked out from the address of data is one too (9.0). `none` by itself is no value laid out, and has no address.

```ents
data t = [1:u32, 2]
data a: *mut ?*u8 = mut none
data b: *?[]u8 = none
data c: *mut [2]?*u32 = mut [((t as u32) * 1) as *u32, none]
global d: ?*u32 = (((t as u32) + 7) & ~3:u32) as *u32

test "none laid out" {
  assert a.* == none && b.* == none && c[1] == none
  if let p = c[0] { assert p.* == 1 } else { assert false }
  if let p = d { assert p.* == 2 } else { assert false }
  a.* = (t as u32) as *u8
  assert a.* != none
}
```

```ents
data a: *mut u8 = mut none
data b: *[2]?*u8 = none
data c: []mut ?*u8 = mut none
data d = none
func e() -> *?*u8 => &none
func f() -> *mut ?*u8 => mut none
global g: ?*mut u8 = mut none
```

```errors
cannot assign none to u8: only an optional (?*T, ?[]T) has a none
cannot assign none to [2]?*u8: only an optional (?*T, ?[]T) has a none
cannot assign none to []mut ?*u8: only an optional (?*T, ?[]T) has a none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none has no address: & takes a literal laid out in memory, a value in memory or an element
`mut none` would be a writable cell, which only `data` declares: declare `data name: *mut ?*u8 = mut none` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut none` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut none` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

## A literal behind an address, given for an optional

A literal is laid out as the type it meets, also where that is an optional of its address and where the literals beside it have agreed on another type first.

```ents
func other(o: ?*(*i32, u8)) -> i32 { let v = o ?? [&(&9, 1), &(&(7:i8), 1)][0]  return v.0.* }
test "a fallback picked of two" { assert other(none) == 9 && other(&(&3, 1)) == 3 }
```

```ents
func one(r: ?*(*i32, u8)) -> i32 => if let q = r { q.0.* } else { 0 }
func both(r: [2]?*(*i32, u8)) -> i32 => one(r[0]) * 10 + one(r[1])
func branches(c: bool) -> i32 => (if c { &(&9, 1) } else { &(&(7:i8), 1) }).one()
func or_none(c: bool) -> i32 => (if c { none } else { &(&(7:i8), 1) }).one()
func picked(c: bool) -> i32 => one([&(&9, 1), none, &(&(7:i8), 1)][0])
func elements() -> i32 => [&(&9, 1), &(&(7:i8), 1)].both() * 100 + [&(&(9:i8), 1), none].both()
test "receivers" {
  assert branches(true) == 9 && branches(false) == 7 && or_none(true) == 0 && or_none(false) == 7
  assert picked(true) == 9 && elements() == 9790
}
```

```ents
func one(r: *(?*i32, u8)) -> i32 => if let q = r.0 { q.* } else { 0 }
func pick(c: bool) -> i32 => (if c { &(&9, 1) } else { &(&(7:i8), 1) }).one()
func none_inside(c: bool) -> i32 => (if c { &(none, 1) } else { &(&(7:i8), 1) }).one()
test "an optional inside" { assert pick(true) == 9 && pick(false) == 7 && none_inside(true) == 0 && none_inside(false) == 7 }
```

The type reaches the literal through whatever gives it, as it does for a pointer or a slice.

```ents
type R = (a: u64, b: u32)
func len(p: ?[]R) -> u32 => if let q = p { q.len } else { 100 }
func branch(c: bool, w: u64, k: u32) -> u32 => len(if c { &[(a: w, b: k)] } else { &[(a: w, b: k), (b: k, a: w)] })
func or_none(c: bool, w: u64, k: u32) -> u32 => len(if c { none } else { &[(a: w, b: k), (b: k, a: w)] })
func typed(c: bool, w: u64, k: u32) -> u32 {
  let v: ?[]R = if c { &[(b: k, a: w), (a: w, b: k)] } elif k == 1 { none } else { &[(b: k, a: w)] }
  return len(v)
}
func fallback(o: ?[]R, w: u64, k: u32) -> u32 => len(o ?? &[(a: w, b: k), (b: k, a: w)])
func elements(w: u64, k: u32) -> u32 {
  let v: [3]?[]R = [&[(a: w, b: k), (b: k, a: w)], none, &[(b: k, a: w)]]
  return len(v[0]) * 10 + len(v[1]) + len(v[2])
}
test "the type reaches each" {
  assert branch(true, 1, 2) == 1 && branch(false, 1, 2) == 2 && or_none(true, 1, 2) == 100 && or_none(false, 1, 2) == 2
  assert typed(true, 1, 2) == 2 && typed(false, 1, 1) == 100 && typed(false, 1, 2) == 1
  assert fallback(none, 1, 2) == 2 && elements(1, 2) == 121
}
```

An array of slices that the program computes stores each where it lies, for an optional of its address as for the address.

```ents
func made(a: i8) -> ?*[2][]i64 => &[&[6, a], &[a, 1, 2]]
func plain(a: i8) -> *[2][]i64 => &[&[6, a], &[a, 1, 2]]
test "slices behind an optional" {
  if let p = made(4) { assert p[0].len == 2 && (p[0][1] ?? 0) == 4 && p[1].len == 3 && (p[1][0] ?? 0) == 4 } else { assert false }
  assert (plain(5)[1][0] ?? 0) == 5
}
```

A none beside an address in a literal takes the type of the place, and the literals beside it do.

```ents
type R = (a: u64, b: u32)
func one(p: ?*R) -> u32 => if let q = p { q.b } else { 100 }
func sum(p: *[2]?*R) -> u32 => one(p[0]) * 2 + one(p[1])
func arguments(w: u64) -> u32 => sum(&[&(a: w, b: 7), none]) + sum(&[none, &(b: 7, a: w)])
func receiver(w: u64) -> u32 => (&[&(a: w, b: 7), none]).sum()
func by_place(w: u64) -> u32 => (&[&(a: w, b: 7), &(b: 7, a: w)]).sum()
func branches(c: bool, w: u64) -> u32 => sum(if c { &[&(a: w, b: 7), none] } else { &[&(a: w, b: 7), &(b: 8, a: w)] })
func picked(w: u64) -> u32 => [&(a: w, b: 7), none, &(b: 8, a: w)][2].one()
test "beside a none" {
  assert arguments(1) == 321 && receiver(1) == 114 && by_place(1) == 21 && branches(true, 1) == 114 && branches(false, 1) == 22 && picked(1) == 8
}
```

## A none in the literals of a set

A none in a literal that `&` lays out takes the type that the literals beside it have there, or the place of the set.

```ents
func set_of(p: ?*i8) -> i32 { let v = [&(none, 2), &(p, 1), &(&9, 4)]  return v[0].1 * 100 + v[1].1 * 10 + v[2].1 }
func branches(c: bool, p: ?*i8) -> i32 { let v = if c { &(none, 1) } else { &(p, 2) }  return v.1 }
func rows(p: *(?*u8, u8)) -> bool { let v = [[p, &(none, 1)], [&(none, 2), p]]  return v[1][0] == p }
func picked(p: *(?*u8, u8)) -> u8 { let v = [[&(none, 1), &(none, 2)][1], p]  return v[0].1 }
func beside(q: *[2]*(?*u8, u8), n: u32) -> u8 { let v = q[n] ?? [&(none, 1), &(none, 2)][0]  return v.1 }
test "one beside a type" {
  assert set_of(none) == 214 && branches(true, none) == 1 && branches(false, none) == 2 && !rows(&(none, 5))
  assert picked(&(none, 5)) == 2 && beside(&[&(none, 5), &(none, 6)], 1) == 6 && beside(&[&(none, 5), &(none, 6)], 2) == 1
}
```

```ents
func one(r: *(?*i32, u8)) -> i32 => if let q = r.0 { q.* } else { r.1 as i32 }
func f(c: bool) -> i32 =>
  (if c { &(none, 1) } else { &(none, 2) }).one() + [&(none, 3), &(&(7:i8), 1)][1].one() + [&(none, 4), &(none, 5)][1].one()
func g(c: bool) -> i32 {
  let v: *(?*i32, u8) = [&(none, 1), &(none, 2)][0]
  return v.one() * 10 + (if c { [&(none, 3), &(none, 4)][0] } else { v }).one()
}
test "one that the place gives" { assert f(true) == 13 && f(false) == 14 && g(true) == 13 && g(false) == 11 }
```

A repeat is one member written once, and what it holds is given the place's type as the members of a set are.

```ents
func one(r: *(?*u8, u8)) -> u8 => r.1
func all(r: *[3]*(?*u8, u8)) -> u8 => r[0].1 + r[2].1
func rows(r: [2]*[2]*(x: u8, y: ?*[1]u16)) -> u32 => if let y = r[1][1].y { y[0] as u32 + r[1][0].x } else { 0 }
func beside(q: *(?*u8, u8)) -> u8 { let v = [[&(none, 1); 3], [q; 3]]  return v[0][2].1 * 10 + v[1][0].1 }
test "repeats" {
  assert [&(none, 1); 3][1].one() == 1 && (&[&(none, 2); 3]).all() == 4 && beside(&(none, 5)) == 15
  assert [&[&(x: 1, y: &[2:u16]), &(y: &[3], x: 4)]; 2].rows() == 4
}
```

What a literal is compared with gives it too.

```ents
func f(p: *(?*u8, u8)) -> bool => p == &(none, 1)
func g(c: bool, p: *(?*u8, u8)) -> bool => p == if c { &(none, 1) } else { &(none, 2) }
func h(c: bool, p: *(?*u8, u8)) -> bool => (if c { &(none, 1) } else { &(none, 2) }) == p || [&(none, 1), &(none, 2)][0] == p
func i(p: *[2]*(?*u8, u8)) -> bool => p == &[&(none, 1), &(none, 2)]
func j(p: ?*(?*u8, u8)) -> bool => &(none, 1) == p && p != &(&(1:u8), 1)
data one: *(?*u8, u8) = (none, 9)
test "another address" { assert !f(one) && !g(true, one) && !h(false, one) && !i(&[one, one]) && !j(one) }
```

Where nothing gives it one it has none, and the type of what is no optional is none for it.

```ents
func f() -> u32 { let v = [&(none, 1), &(none, 2)]  let x: u8 = v[0].0  return 1 }
func g(n: u32) -> u32 { let v = (&[&(none, 1), &(none, 2)])[n] ?? &(none, 3)  return 1 }
func h() -> bool => &(none, 1) == &(none, 2)
func i() -> u32 { let v = [&(&(1:i8), 1), &(none, 2:u32)]  return v[0].1 }
func j(c: bool, p: *i8) -> i32 { let v = if c { &(none, 1) } else { &(p, 2) }  return v.1 }
func k(p: *(*u8, u8)) -> bool => p == &(none, 1)
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
cannot assign none to *i8: only an optional (?*T, ?[]T) has a none
cannot assign none to *i8: only an optional (?*T, ?[]T) has a none
cannot assign none to *u8: only an optional (?*T, ?[]T) has a none
```

An optional that a literal stores where the program runs may be none there.

```ents
func lit(x: ?[]u8) -> ?[]u8 { let p = &(x, 1:u32)  return p.0 }
func rows(x: ?[]u8, y: ?*u8) -> bool { let p = &[(x, y, 1:u32), (x, y, 2)]  return p[0].0 == none && p[1].1 == none && p[1].2 == 2 }
test "a none in a literal" { assert lit(none) == none && lit("ab") != none && rows(none, none) }
```

## An optional address of an array, given for an optional slice

It is the slice of the array where it is there, and none where it is none.

```ents
data five: *[5]u8 = [1, 2, 3, 4, 5]
type Row = (tag: []u8, rest: ?[]u8)
func length(s: ?[]u8) -> u32 => if let there = s { there.len } else { 99 }
func given(z: ?*[5]u8) -> u32 => length(z)
func held(z: ?*[5]u8) -> u32 {
  let row: Row = ("a", z)
  let s: ?[]u8 = none
  s = z
  return length(row.rest) * 100 + length(s)
}
test "there and not there" { assert given(five) == 5 && given(none) == 99 && held(five) == 505 && held(none) == 9999 }
```

## A number behind an optional address

A number inside a literal after `&` is what it may be until the literal meets its type (Memory, A number behind an address takes its type where it meets one), also where that is an optional, and where a none stands beside it.

```ents
func one(p: ?*i64) -> i64 => if let q = p { q.* } else { 0 }
func two(p: [2]?*i64) -> i64 => p[0].one() + p[1].one()
func part(p: *(?*i64, u8)) -> i64 => p.0.one() + p.1 as i64
func row(p: ?[]i64) -> i64 { if let q = p { return q[0] ?? 9 }  return -1 }
test "a number past i32" {
  assert one(&5000000000) == 5000000000 && (&5000000000).one() == 5000000000
  assert two([&5000000000, none]) == 5000000000 && [none, &5000000000].two() == 5000000000 && [&5000000000, &(7:i8)].two() == 5000000007
  assert (&(&5000000000, 1)).part() == 5000000001 && [&(&5000000000, 1), &(none, 2)][0].part() == 5000000001 && [&(&5000000000, 1), &(none, 2)][1].part() == 2
  assert row(&[5000000000, 2]) == 5000000000 && [&[5000000000, 2], &[7:i8], none][0].row() == 5000000000 && [&[5000000000, 2], &[7:i8], none][2].row() == -1
}
```

```ents
func whole(p: ?*(?*i64, u8)) -> i64 { if let r = p { return if let q = r.0 { q.* } else { r.1 as i64 } }  return -1 }
func given(c: u32) -> i64 => whole(if c == 0 { &(&5000000000, 1) } elif c == 1 { &(none, 2) } elif c == 2 { &(&(7:i8), 3) } else { none })
func received(c: u32) -> i64 => (if c == 0 { &(&5000000000, 1) } elif c == 1 { &(none, 2) } elif c == 2 { &(&(7:i8), 3) } else { none }).whole()
func other(p: *[2]*i64, q: ?*i64, n: u32) -> i64 => (p[n] ?? &5000000000).* + (q ?? &6000000000).*
test "in branches, and as a fallback" {
  assert given(0) == 5000000000 && given(1) == 2 && given(2) == 7 && given(3) == -1
  assert received(0) == 5000000000 && received(1) == 2 && received(2) == 7 && received(3) == -1
  assert other(&[&1, &2], none, 0) == 6000000001 && other(&[&1, &2], &3, 5) == 5000000003
}
```

```ents
type L = (v: *i64, next: ?*L)
func sum(l: *L) -> i64 => l.v.* + if let n = l.next { n.sum() } else { 0 }
test "a list written out" {
  assert sum(&(v: &5000000000, next: &(v: &(1:i8), next: none))) == 5000000001
  assert (&(v: &5000000000, next: &(v: &(1:i8), next: none))).sum() == 5000000001
}
```

## A none beside a number that does not fit

A receiver's set is first what it is by itself, and where that comes to nothing, what the function's first parameter says it is. The second look says what is wrong, at the number, whatever the first one found.

```ents
func v(p: *(u8, ?*i8)) -> i32 { if let q = p.1 { return q.* as i32 }  return 0 }
func f(t: bool) -> i32 => (if t { &(1, none) } else { &(2, &128) }).v()
func g(t: bool) -> i32 => (if t { &(300, none) } else { &(2, &128) }).v()
func h(t: bool) -> i32 => (if t { &(1, none) } else { &(2, &1.5) }).v()
```

```errors
cannot assign int(128) to i8
cannot assign int(300) to u8
cannot assign int(128) to i8
cannot assign float(1.5) to i8
```

```ents
func v(p: *(u8, ?*(*i32, *i8))) -> i32 { if let q = p.1 { return q.1.* as i32 }  return 0 }
func w(p: [2]*(u8, ?*(*i32, *i8))) -> i32 { if let q = p[1].1 { return q.1.* as i32 }  return 0 }
func f(t: bool) -> i32 => (if t { &(1, none) } else { &(2, &(&9, &128)) }).v()
func g() -> i32 => [&(1, none), &(2, &(&9, &128))].w()
```

```errors
cannot assign int(128) to i8
cannot assign int(128) to i8
```

```ents
func v(p: *(u8, ?*i8)) -> i32 { if let q = p.1 { return q.* as i32 }  return 0 }
func f(t: bool) -> i32 => (if t { &(1, none) } else { &(2, &-128) }).v()
test "one that fits" { assert f(true) == 0 && f(false) == -128 }
```

## A none beside a value that has none

What has no none says so at the `none`, with the type that it is a value of: the place's, where the set is given to one.

```ents
func f(t: bool) { let v: [2]u8 = if t { none } else { [1, 2] } }
func g(a: [2]u8) { }
func h(t: bool) { g(if t { [1, 2] } else { none }) }
```

```errors
cannot assign none to [2]u8: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to [2]u8: only an optional (?*T, ?[]T) has a none
```

And its own by default, where nothing is given:

```ents known-bug=#977
func f(t: bool) { let v = if t { none } else { [1, 2] } }
func g(t: bool) { let v = if t { [1; 2] } else { none } }
func h(t: bool) { let v = if t { none } else { [[1, 2], [3, 4]] } }
```

```errors
cannot assign none to [2]i32: only an optional (?*T, ?[]T) has a none
cannot assign none to [2]i32: only an optional (?*T, ?[]T) has a none
cannot assign none to [2][2]i32: only an optional (?*T, ?[]T) has a none
```

## An `if let` that waits for the one around it

A branch that is an `if let` itself has its numbers in the type that the outer one is given, which is no mistake of its own:

```ents
func f() -> f64 { let v: ?*?*u32 = 1  return if let q = v { if let r = q.* { 1.0 } else { 0.5 } } else { 0.5 } }
```

```errors
cannot assign int(1) to ?*?*u32: an address needs an explicit cast (1 as *?*u32)
```

## What was refused still has its type

An element at an index that is out of range, and a range that does not fit, are of the types they would be, and so is a part of one. What is wrong with their use is said too.

```ents
type P = (a: u8, b: [2]u8)
data m = mut [1:u8, 2, 3]
data ps = mut [P(1, [2, 3]), P(4, [5, 6])]
func f() -> u32 {
  m[9] = 1.5
  ps[9].b[1] = 1.5
  let row = m[1..9]
  for v in row { let x = v.x }
  row.len = 1.5
  let p = &m[9]
  return p
}
```

```errors
index 9 out of bounds for *mut [3]u8
cannot assign float(1.5) to u8
index 9 out of bounds for *mut [2]P
cannot assign float(1.5) to u8
range 1..9 is out of bounds for *mut [3]u8
no field 'x' on type u8
cannot assign float(1.5) to u32
index 9 out of bounds for *mut [3]u8
cannot assign *mut u8 to u32
```

## What an if let writes in a deferred call

A deferred call runs where its block is left, so what the branches of an `if let` in one assign is assigned after the block: nothing that was compared before it is known of the variable then.

```ents
enum Step { Stay, Go(by: u32) }
data buf = mut [0:u8; 12]
global next: Step = Stay
func keep(v: u32) { }
func by_variant(x: u32) -> u8 {
  assert x < 12
  do { defer keep(if let Go(by) = next { x = by  1 } else { 2 }) }
  return buf[x]
}
func by_optional(x: u32, p: ?*u32) -> u8 {
  assert x < 12
  do { defer keep(if let q = p { x = q.*  1 } else { 2 }) }
  return buf[x]
}
func ends_optional(x: u32, p: ?*u32) -> u32 {
  return 0 when p == none
  do { defer keep(if let b = buf[x] { p = none  b } else { 2 }) }
  return p.*
}
func reads_only(x: u32, p: ?*u32) -> u8 {
  assert x < 12
  do { defer keep(if let q = p { q.* } else { x }) }
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 7: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 12: compare them again before this index
cannot dereference ?*u32: it may be none — resolve it with 'if let' or '??' first. 'p' was compared with none, but 'p' is assigned on line 17: compare it again before this
```

<!-- spec:end -->
