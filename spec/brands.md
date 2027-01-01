# Brands

Brands (reference 2.13), of values held in registers and of addresses, the tables they index, and the names of number types (reference 2.11), with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and a module with one is refused with those errors.

<!-- spec:begin compile -->

## A brand is a type of its own

`type RopeId = brand u32` declares a brand. A value of it is a value of the brand, an untyped constant, or a value made one with `as`. It is read as a number with `as`.

```ents
type RopeId = brand u32
type CellId = brand u32
def first = 1

func rope(id: RopeId) -> u32 => id as u32
func made(n: u32, c: CellId, r: RopeId) -> u32 {
  let a: RopeId = 3
  let b: RopeId = 2 * first + 1
  return rope(r) + rope(0) + rope(a) + rope(b) + rope(n as RopeId) + rope(c as RopeId)
}

test "a brand is made of a constant, of its own brand and with as" {
  assert made(10, 20 as CellId, 30) == 3 + 3 + 10 + 20 + 30
  assert rope(7) == 7
}
```

A value of another brand is no value of it, and neither is a plain number. A brand is no number.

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

That holds for every place a value is given to: a `let`, an assignment, a result, a `return ... when`, a global.

```ents
type RopeId = brand u32
global next: RopeId = 1
global count: u32 = 0

func f(n: u32, r: RopeId) -> RopeId {
  let a: RopeId = n
  r = n
  next = n
  count = r
  return n when r == 1
  return n
}
```

```errors
cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign RopeId to u32
cannot assign u32 to RopeId
cannot assign u32 to RopeId
```

A field of a struct and a part of a tuple or an array are places too.

```ents
type RopeId = brand u32
type Rope = (id: RopeId, length: u32)
type Row = [2]RopeId

func f(n: u32, r: RopeId) {
  let a = Rope(n, 1)
  let b: Rope = (n, 1)
  let c: Row = [n, 2]
  let d: (RopeId, u32) = (n, r)
}
```

```errors
field id: cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign RopeId to u32
```

An argument says which it is, and a method call's receiver that it is the receiver.

```ents
type RopeId = brand u32
type CellId = brand u32
func take(r: RopeId, c: CellId) -> u32 => 0
func id(r: RopeId) -> RopeId => r

func f(r: RopeId, c: CellId, n: u32) -> u32 {
  let a = take(c, r)
  let b = take(n, n)
  let d = n.id()
  return take(1, 2) + take(r, c)
}
```

```errors
argument 1: cannot assign CellId to RopeId
argument 2: cannot assign RopeId to CellId
argument 1: cannot assign u32 to RopeId
argument 2: cannot assign u32 to CellId
receiver: cannot assign u32 to RopeId
```

A typed constant is a typed value: only an untyped one is a value of a brand.

```ents
type RopeId = brand u32
def three = 3
def typed = 3:u32

func f() {
  let a: RopeId = three
  let b: RopeId = typed
  let c: RopeId = (5:u32)
  let d: RopeId = three * 2
}
```

```errors
cannot assign u32 to RopeId
cannot assign u32 to RopeId
```

A variable whose `let` writes no type has a type, and is no constant.

```ents
type RopeId = brand u32
func f() {
  let m = 5
  let a: RopeId = m
}
```

```errors
cannot assign i32 to RopeId
```

A constant is a value of the brand where it is one of the type the brand is of.

```ents
type RopeId = brand u32
func f() {
  let a: RopeId = -1
  let b: RopeId = 4294967296
  let c: RopeId = 5.0
  let d: RopeId = true
}
```

```errors
cannot assign int(-1) to RopeId
cannot assign int(4294967296) to RopeId
cannot assign float(5) to RopeId
cannot assign bool to RopeId
```

A brand of an integer is no float, as an integer is none, and it widens to no wider integer.

```ents
type RopeId = brand u32
func f(r: RopeId) {
  let b: f64 = r
  let c: u64 = r
}
```

```errors
an integer never becomes a float implicitly: write r to f64
cannot assign RopeId to u64
```

A name for a brand is the brand, as any name is the type it names.

```ents
type RopeId = brand u32
type Alias = RopeId

func back(a: Alias) -> RopeId => a
test "a name for a brand is the brand" {
  let r: RopeId = 4
  let a: Alias = r
  assert back(a) == r
  assert a == 4
}
```

A brand of a brand is another brand. `as` reads it as the brand it is of, or as the number.

```ents
type RopeId = brand u32
type Deep = brand RopeId

func f(r: RopeId, d: Deep, n: u32) -> u32 {
  let v = d as RopeId
  let u = d as u32
  let t = n as Deep
  let s = r as Deep
  return u + (v as u32) + (t as u32) + (s as u32)
}
test "a brand of a brand" {
  assert f(1, 2, 3) == 2 + 2 + 3 + 1
}
```

```ents
type RopeId = brand u32
type Deep = brand RopeId

func f(r: RopeId, d: Deep) -> bool {
  let z: Deep = r
  let w: RopeId = d
  return d == r
}
```

```errors
cannot assign RopeId to Deep
cannot assign Deep to RopeId
'==' cannot be applied to Deep and RopeId: a brand compares with its own brand or a constant
```

A brand is declared once, as any type is.

```ents
type RopeId = brand u32
type RopeId = brand u64
```

```errors
'RopeId' is already declared (first declared at 1:6)
```

## A brand costs nothing

A brand is checked and then gone: a value of it is held as its type is, and the module is the one the same program has with each brand the type it is of.

```ents
type RopeId = brand u32
type Wide = brand i64
type Real = brand f64

global next: RopeId = 1
global made = 4 as RopeId

export func bump(r: RopeId) -> RopeId {
  next = r
  made = next
  next = 5
  return made
}
export func wide(w: Wide, x: Real) -> i64 => w as i64 + ((x as f64) to i64)

test "globals and results of a brand" {
  assert bump(9) == 9
  assert next == 5
  assert wide(-3, 2.5) == -1
}
```

A brand is the type of a parameter, a result, a variable, a field and an element.

```ents
type RopeId = brand u32
type Rope = (id: RopeId, length: u32)

func longer(a: Rope, b: Rope) -> RopeId => if a.length > b.length { a.id } else { b.id }
func ids() -> [3]RopeId => [1, 2, 3]

test "a brand in a struct and in an array" {
  let a = Rope(7, 10)
  let b: Rope = (id: 8, length: 20)
  assert longer(a, b) == 8
  let row = ids()
  assert row[2] == 3
  let pair = (row[0], a.id)
  assert pair.0 == 1 && pair.1 == 7
}
```

## A brand is compared, never computed with

A brand compares with a value of its own brand or an untyped constant, with the comparisons of the type it is of. The result is a `bool`.

```ents
type RopeId = brand u32

func next(r: RopeId) -> RopeId => (r as u32 + 1) as RopeId

test "ids compare" {
  let r: RopeId = 3
  assert r == 3
  assert 3 == r
  assert r != 4
  assert r < next(r)
  assert next(r) != r
  assert r <= r && r >= r
  assert next(r) > 3
}
```

No arithmetic applies to it, no bitwise operator and no shift.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) {
  let a = r + 1
  let b = r - 1
  let c = r * r
  let d = r / n
  let e = r % 2
}
```

```errors
'+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'-' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'*' cannot be applied to RopeId and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'/' cannot be applied to RopeId and u32: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'%' cannot be applied to RopeId and int(2): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
```

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) {
  let a = r & 1
  let b = r | n
  let c = r ^ r
  let d = r << 1
  let e = r >> 1
  let g = r <<< 1
  let h = r >>> 1
}
```

```errors
'&' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'|' cannot be applied to RopeId and u32: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'^' cannot be applied to RopeId and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'<<' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'>>' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'<<<' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'>>>' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
```

It is no operand on the right either, and no count of a shift.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) {
  let a = n + r
  let b = 1 + r
  let c = n << r
  let d = 1 << r
}
```

```errors
'+' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'+' cannot be applied to int(1) and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'<<' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
'<<' cannot be applied to int(1) and RopeId: a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one
```

The message names the operand that is the brand as it is written.

```ents
type RopeId = brand u32
type Pair = (a: RopeId, b: u32)
func f(p: Pair, row: [2]RopeId, n: u32) {
  let a = p.a + 1
  let b = n + row[1]
  let c = n + 1 as RopeId
  let d = (row[0]) + 1
}
```

```errors
'+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; p.a as u32 reads it as a number, and as RopeId makes one
'+' cannot be applied to u32 and RopeId: a brand is compared, never computed with; (row[1]) as u32 reads it as a number, and as RopeId makes one
'+' cannot be applied to u32 and RopeId: a brand is compared, never computed with; (1 as RopeId) as u32 reads it as a number, and as RopeId makes one
'+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; (row[0]) as u32 reads it as a number, and as RopeId makes one
```

Nor does `-`, `~` or `!`.

```ents
type RopeId = brand u32
func f(r: RopeId) {
  let a = -r
  let b = ~r
  let c = !r
}
```

```errors
'-' cannot be applied to RopeId: a brand is compared, never computed with
'~' cannot be applied to RopeId: a brand is compared, never computed with
'!' cannot be applied to RopeId: a brand is compared, never computed with
```

A compound assignment computes, so a brand takes none. What is computed is computed with the number and made a brand again.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) {
  r += 1
  r -= n
  r *= r
  r <<= 1
  r >>= n
  r &= 3
}
```

```errors
'+=' cannot be applied to RopeId and int(1): a brand is compared, never computed with; write r = (r as u32 + …) as RopeId
'-=' cannot be applied to RopeId and u32: a brand is compared, never computed with; write r = (r as u32 - …) as RopeId
'*=' cannot be applied to RopeId and RopeId: a brand is compared, never computed with; write r = (r as u32 * …) as RopeId
'<<=' cannot be applied to RopeId and int(1): a brand is compared, never computed with; write r = (r as u32 << …) as RopeId
'>>=' cannot be applied to RopeId and u32: a brand is compared, never computed with; write r = (r as u32 >> …) as RopeId
'&=' cannot be applied to RopeId and int(3): a brand is compared, never computed with; write r = (r as u32 & …) as RopeId
```

```ents
type RopeId = brand u32
type Pair = (a: RopeId, b: u32)
func f(p: Pair) {
  p.a += 1
}
```

```errors
'+=' cannot be applied to RopeId and int(1): a brand is compared, never computed with; write p.a = (p.a as u32 + …) as RopeId
```

On the right of one a brand computes with nothing either. A count says so, and any other value is given to the variable's type.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) {
  n <<= r
  n >>>= r
  n += r
  n -= r
}
```

```errors
'<<=' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number
'>>>=' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number
cannot assign RopeId to u32
cannot assign RopeId to u32
```

It is written with the number.

```ents
type RopeId = brand u32
func after(r: RopeId, n: u32) -> RopeId {
  let next = r
  next = (next as u32 + n) as RopeId
  return next
}
test "the number is computed with" {
  assert after(3, 4) == 7
}
```

Compared with a value of another brand it is an error.

```ents
type RopeId = brand u32
type CellId = brand u32
func f(r: RopeId, c: CellId) -> bool {
  let a = r == c
  let b = c > r
  return a
}
```

```errors
'==' cannot be applied to RopeId and CellId: a brand compares with its own brand or a constant
'>' cannot be applied to CellId and RopeId: a brand compares with its own brand or a constant
```

Compared with a typed value of another type it is an error that says how to make one of the brand: `as` where that converts the value, and `to` first where it does not.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32, a: u8, c: i32, e: bool) -> bool {
  let x0 = r < n
  let x1 = r == a
  let x2 = r == c
  let x3 = r == e
  let x4 = n >= r
  return x0
}
```

```errors
'<' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; n as RopeId makes one
'==' cannot be applied to RopeId and u8: a brand compares with its own brand or a constant; a as RopeId makes one
'==' cannot be applied to RopeId and i32: a brand compares with its own brand or a constant; c as RopeId makes one
'==' cannot be applied to RopeId and bool: a brand compares with its own brand or a constant; e as RopeId makes one
'>=' cannot be applied to u32 and RopeId: a brand compares with its own brand or a constant; n as RopeId makes one
```

```ents
type RopeId = brand u32
func f(r: RopeId, b: u64, d: f64) -> bool {
  let x1 = r == b
  let x2 = r == d
  let x3 = (b * 2) < r
  return x1
}
```

```errors
'==' cannot be applied to RopeId and u64: a brand compares with its own brand or a constant; (b to u32) as RopeId makes one
'==' cannot be applied to RopeId and f64: a brand compares with its own brand or a constant; (d to u32) as RopeId makes one
'<' cannot be applied to u64 and RopeId: a brand compares with its own brand or a constant; ((b * 2) to u32) as RopeId makes one
```

```ents
type RopeId = brand u32
def typed = 3:u32
func f(r: RopeId, a: u8, t: (u32, u32)) -> bool {
  let x1 = r == (a + 1)
  let x2 = r == t
  let x3 = r == typed
  return x1
}
```

```errors
'==' cannot be applied to RopeId and u8: a brand compares with its own brand or a constant; (a + 1) as RopeId makes one
'==' cannot be applied to RopeId and (u32, u32): a brand compares with its own brand or a constant
'==' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; typed as RopeId makes one
```

A constant it is compared with is one of the type it is of.

```ents
type RopeId = brand u32
func f(r: RopeId) -> bool {
  let a = r == -1
  let b = r == 1.5
  let c = r == 4294967296
  let d = r == true
  let e = (false) != r
  return a
}
```

```errors
'==' cannot be applied to RopeId and int(-1): -1 is no u32, which RopeId is a brand of
'==' cannot be applied to RopeId and float(1.5): 1.5 is no u32, which RopeId is a brand of
'==' cannot be applied to RopeId and int(4294967296): 4294967296 is no u32, which RopeId is a brand of
'==' cannot be applied to RopeId and bool: true is no u32, which RopeId is a brand of
'!=' cannot be applied to bool and RopeId: false is no u32, which RopeId is a brand of
```

A def of an untyped constant is one, and so is a constant expression.

```ents
type RopeId = brand u32
def three = 3
def made = 3 as RopeId

func same(r: RopeId) -> bool => r == three && r == three + 0 && r == made
test "a brand compares with a def" {
  assert same(3)
  assert !same(4)
  assert made == 3
  assert made <= made
}
```

A comparison of a brand is a condition as any comparison is.

```ents
type RopeId = brand u32
func count(r: RopeId) -> u32 {
  let n: u32 = 0
  while r < 10 {
    r = (r as u32 + 1) as RopeId
    n += 1
  }
  return if r == 10 { n } else { 0 }
}
test "a brand in a condition" {
  assert count(7) == 3
}
```

## Builtins

A brand is no operand of a builtin: each computes.

```ents
type RopeId = brand u32
type Real = brand f64
type Wide = brand i64
func f(r: RopeId, x: Real, w: Wide) {
  let a = clz(r)
  let b = ctz(r)
  let c = popcnt(r)
  let d = abs(w)
  let e = sqrt(x)
  let g = floor(x)
}
```

```errors
clz cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number
ctz cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number
popcnt cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number
abs cannot be applied to Wide: a brand is compared, never computed with; w as i64 reads it as a number
sqrt cannot be applied to Real: a brand is compared, never computed with; x as f64 reads it as a number
floor cannot be applied to Real: a brand is compared, never computed with; x as f64 reads it as a number
```

`min` and `max` compare. Of values of one brand, or of one and constants, they are that brand.

```ents
type RopeId = brand u32
func f(r: RopeId) -> u32 {
  let a = min(r, 3)
  let b: u32 = a
  let c = max(r, r)
  let d: u32 = c
  return 0
}
```

```errors
cannot assign RopeId to u32
cannot assign RopeId to u32
```

Of a brand and a typed value of another type, or of another brand, they are an error.

```ents
type RopeId = brand u32
type Wide = brand i64
func f(r: RopeId, n: u32, w: Wide) {
  let a = min(r, n)
  let b = min(n, r)
  let c = max(r, w)
}
```

```errors
min cannot be applied to RopeId and u32: a brand compares with its own brand or a constant
min cannot be applied to RopeId and u32: a brand compares with its own brand or a constant
max cannot be applied to RopeId and Wide: a brand compares with its own brand or a constant
```

A constant among their operands is one of the brand.

```ents
type RopeId = brand u32
func f(r: RopeId) {
  let a = min(r, 1.5)
  let b = max(-1, r)
}
```

```errors
cannot assign float(1.5) to RopeId
cannot assign int(-1) to RopeId
```

They are of a brand of a number, as a function and as a method, and compute in the number the brand is of (#897).

```ents
type RopeId = brand u32
type Level = brand i16
type Wide = brand u64
type Temp = brand f32

func a(r: RopeId, s: RopeId) -> RopeId => max(r, s)
func c(r: Level) -> Level => max(r, -3)
func d(r: Wide, s: Wide) -> Wide => r.min(s)
func e(r: Temp, s: Temp) -> Temp => max(r, s)
func f(r: Level) -> Level => min(4, r)

test "min and max of brands" {
  assert a(3 as RopeId, 9 as RopeId) == 9
  assert c(-7 as Level) == -3 && c(4 as Level) == 4
  assert d((5000000000:u64) as Wide, 7 as Wide) == 7
  assert e((1.5:f32) as Temp, (-2.0:f32) as Temp) == 1.5
  assert f(9 as Level) == 4 && f(-9 as Level) == -9
}
```

A brand of what is no number has no lesser and no greater: a `bool`, a struct, an array, an enum.

```ents
enum E { A, B }
type Flag = brand bool
type Pair = brand (a: u32, b: u32)
type Row = brand [2]u32
type Kind = brand E
type RopeId = brand u32
func a(r: Flag, s: Flag) -> Flag => max(r, s)
func b(r: Pair, s: Pair) -> Pair => max(r, s)
func c(r: Row, s: Row) -> Row => min(r, s)
func d(r: Kind, s: Kind) -> Kind => min(r, s)
func e(r: Flag) -> Flag => r.max(true)
func f(r: Flag, s: RopeId) -> RopeId => max(r, s)
func g(r: RopeId, s: Flag) -> RopeId => max(r, s)
```

```errors
max cannot be applied to Flag: it is a brand of bool, which is no number
max cannot be applied to Pair: it is a brand of (a: u32, b: u32), which is no number
min cannot be applied to Row: it is a brand of [2]u32, which is no number
min cannot be applied to Kind: it is a brand of E, which is no number
max cannot be applied to Flag: it is a brand of bool, which is no number
max cannot be applied to Flag: it is a brand of bool, which is no number
max cannot be applied to RopeId and Flag: a brand compares with its own brand or a constant
```

Of constants they are a constant, as of numbers: computed exactly, a value of the brand's type, and a constant wherever one is wanted. The released compiler computes them where the program runs (#904).

```ents known-bug=#904
type Id = brand u8
export func f() -> u8 => (max(250 as Id, 255) as u8) + 1
export func g() -> u8 => (min(250 as Id, 1) as u8) - 2
```

```errors
256 does not fit u8: a constant does not wrap. To wrap, write 0:u8
-1 does not fit u8: a constant does not wrap. To wrap, write 255:u8
```

```ents known-bug=#904
type Id = brand u8
def most = max(250 as Id, 255)
global least: Id = min(2 as Id, 3)
export func f() -> u8 => (most as u8) - (least as u8)
export func row() -> u32 => [7:u32; max(1 as Id, 2) as u8][1]
test "min and max of constants of a brand" {
  assert f() == 253 && row() == 7
}
```

## A value of a brand is no number

A constant of a brand is no length of an array and no repeat count.

```ents
type RopeId = brand u32
def four = 4 as RopeId
func f() {
  let a: [four]u8 = [0; 4]
}
```

```errors
array length must be a number, not RopeId: four as u32 reads it as one
```

```ents
type RopeId = brand u32
def four = 4 as RopeId
func f() {
  let b = [1:u8; four]
}
```

```errors
repeat count must be a number, not RopeId: four as u32 reads it as one
```

It is no count of a loop.

```ents
type RopeId = brand u32
def four = 4 as RopeId
global ids = [1 as RopeId; 4]
func next(r: RopeId) -> RopeId => r
func f(r: RopeId) {
  for i in four { }
  for i in r { }
  for i in (r) { }
  for i in ids[0] { }
  for i in next(r) { }
}
```

```errors
cannot iterate over RopeId: a brand is an id, not a count; four as u32 reads it as a number
cannot iterate over RopeId: a brand is an id, not a count; r as u32 reads it as a number
cannot iterate over RopeId: a brand is an id, not a count; (r) as u32 reads it as a number
cannot iterate over RopeId: a brand is an id, not a count; ids[0] as u32 reads it as a number
cannot iterate over RopeId: a brand is an id, not a count; next(r) as u32 reads it as a number
```

It is no number where one is wanted, and a variable it gives its type to is of the brand.

```ents
type RopeId = brand u32
def four = 4 as RopeId
func f() {
  let d: u32 = four
  let g = four
  let h: u32 = g
  let b = four + 1
}
```

```errors
cannot assign RopeId to u32
cannot assign RopeId to u32
'+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; four as u32 reads it as a number, and as RopeId makes one
```

It is a value of the brand.

```ents
type RopeId = brand u32
def four = 4 as RopeId
def five = four
global start = four

func same(r: RopeId) -> bool => r == four
test "a def of a brand" {
  let e: RopeId = five
  assert same(e)
  assert start == 4
}
```

A brand indexes only a table that claims it, and nothing held by value is one.

```ents
type RopeId = brand u32
func f(r: RopeId, n: u32) -> u32 {
  let d = [1, 2, 3]
  let e = d[r]
  let c = n[r]
  return e
}
```

```errors
RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number
RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number
```

A brand of a number has no elements and no fields.

```ents
type RopeId = brand u32
func f(r: RopeId) {
  let a = r[0]
  let b = r.x
}
```

```errors
cannot index type RopeId — indexing requires an array, slice, or pointer type
no field 'x' on type RopeId
```

## A brand of `bool`

A brand of `bool` is compared, as any brand is: `g == true` tests it. `true` and `false` written where one is wanted are values of it.

```ents
type Flag = brand bool
def yes = true

func flipped(g: Flag) -> Flag {
  return false when g == true
  return true
}
test "a flag is compared" {
  let g: Flag = true
  assert flipped(g) == false
  assert flipped(false) == yes
  assert g == (true)
  let h: Flag = yes
  assert h == g
  assert g != false
}
```

So are they where they are a part of a tuple or an element of an array (#898). Beside a value of the brand the elements agree first, and a `bool` that is no constant written out is none.

```ents
type Flag = brand bool
type Id = brand u32
type Row = (on: Flag, id: Id)

func on(g: Flag) -> u32 => if g == true { 1 } else { 0 }
test "flags in literals" {
  let q: (Flag, u32) = (true, 1)
  let r: Row = (on: false, id: 7)
  let v: [2]Flag = [true, false]
  let t: [2]Row = [(true, 1), (on: false, id: 2)]
  assert on(q.0) + on(r.on) + on(v[0]) + on(v[1]) + on(t[0].on) + on(t[1].on) == 3
}
```

```ents
type Flag = brand bool
func f(g: Flag, c: bool) {
  let s: [2]Flag = [g, false]
  let k: Flag = if c { true } else { false }
  let j: [2]Flag = [true, c]
  let i: (Flag, Flag) = (c, true)
}
```

```errors
elements have different types: Flag and bool (cast one explicitly)
cannot assign bool to Flag
cannot assign bool to Flag
cannot assign bool to Flag
```

It is no condition: of an `if`, a `while`, an `assert` or a `when`.

```ents
type Flag = brand bool
func f(g: Flag) -> u32 {
  if g { return 1 }
  while g { }
  assert g
  return 2 when g
  return 0
}
```

```errors
condition must be bool, not Flag: a brand is compared, never tested; g == true tests it
condition must be bool, not Flag: a brand is compared, never tested; g == true tests it
condition must be bool, not Flag: a brand is compared, never tested; g == true tests it
condition must be bool, not Flag: a brand is compared, never tested; g == true tests it
```

It is no operand of `&&`, `||` or `!`.

```ents
type Flag = brand bool
func f(g: Flag, c: bool) {
  let a = g && c
  let b = c || g
  let d = !g
}
```

```errors
operand of '&&' must be bool, not Flag: a brand is compared, never tested; g == true tests it
operand of '||' must be bool, not Flag: a brand is compared, never tested; g == true tests it
'!' cannot be applied to Flag: a brand is compared, never computed with
```

No brand is a condition.

```ents
type RopeId = brand u32
type Pair = brand (a: u32, b: u32)
func f(r: RopeId, p: Pair, c: bool) {
  if r { }
  while p { }
  let a = r && c
}
```

```errors
condition must be bool, not RopeId: a brand is compared, never tested; r == true tests it
condition must be bool, not Pair: a brand is compared, never tested; p == true tests it
operand of '&&' must be bool, not RopeId: a brand is compared, never tested; r == true tests it
```

A `bool` that is computed is a `bool`, which `as` makes one.

```ents
type Flag = brand bool
func f(c: bool) {
  let e: Flag = c
  let h: Flag = 1 == 1
  let j: Flag = if c { true } else { false }
  let p: Flag = !true
}
```

```errors
cannot assign bool to Flag
cannot assign bool to Flag
cannot assign bool to Flag
cannot assign bool to Flag
```

```ents
type Flag = brand bool
func f(g: Flag, c: bool) -> bool {
  let h: bool = g
  let k = g == c
  let b = g == (1 == 1)
  return k
}
```

```errors
cannot assign Flag to bool
'==' cannot be applied to Flag and bool: a brand compares with its own brand or a constant; c as Flag makes one
'==' cannot be applied to Flag and bool: a brand compares with its own brand or a constant; (1 == 1) as Flag makes one
```

```ents
type Flag = brand bool
func flag(c: bool) -> Flag => (if c { true } else { false }) as Flag
func plain(g: Flag) -> bool => g as bool
test "as makes a flag and reads one" {
  assert flag(true) == true
  assert plain(flag(false)) == false
  assert (3 > 2) as Flag == true
}
```

It has the comparisons of a `bool`, and a constant it is compared with is a `bool`.

```ents
type Flag = brand bool
func f(g: Flag) -> bool {
  let l = g < g
  let m = g == 1
  let n = g & g
  return l
}
```

```errors
'<' cannot be applied to bool: cast it to an integer first
'==' cannot be applied to Flag and int(1): 1 is no bool, which Flag is a brand of
'&' cannot be applied to Flag and Flag: a brand is compared, never computed with; g as bool reads it as a number, and as Flag makes one
```

A cast of a constant `bool`, to a brand of it or to `bool`, is a constant.

```ents
type Flag = brand bool
def on = true as Flag
def off = (false as Flag) as bool
def plain = true as bool
global now: Flag = on
global later: bool = off
func f() -> bool => (now as bool) && plain && !later
test "constants" { assert f() }
```

## A brand of a float

A brand of a float takes a float constant, and has the comparisons of a float.

```ents
type Real = brand f64

func half(x: Real) -> Real => (x as f64 / 2.0) as Real
test "a brand of a float" {
  let a: Real = 1.5
  assert a < 2.5
  assert half(a) == 0.75
  assert ((2.5:f32) as Real) == 2.5
}
```

```ents
type Real = brand f64
func f(x: Real) -> bool {
  let b: Real = 1
  let e = x == 1
  return e
}
```

```errors
integer literal at Real: write 1.0
'==' cannot be applied to Real and int(1): 1 is no f64, which Real is a brand of
```

## Casts

`as` makes a brand and reads one. The conversion is the one between the types they are held as: it may widen.

```ents
type RopeId = brand u32
type CellId = brand u32
type Small = brand u8

func f(r: RopeId, s: Small, n: u8) -> u64 {
  let a = r as u64
  let b = s as RopeId
  let c = n as RopeId
  let d = r as CellId
  let e = r as RopeId
  let g = 5 as RopeId
  return a + (b as u64) + (c as u64) + (d as u64) + (e as u64) + (g as u64)
}
test "as goes in and out of a brand" {
  assert f(1, 2, 3) == 1 + 2 + 3 + 1 + 1 + 5
}
```

Where `as` would not convert the number, `to` is what converts it, and that is said.

```ents
type RopeId = brand u32
type Real = brand f64
type Wide = brand i64
func f(r: RopeId, w: u64, x: f32, y: Real, z: Wide) {
  let a = w as RopeId
  let b = x as RopeId
  let c = r as f32
  let d = y as f32
  let e = z as i32
}
```

```errors
cannot cast u64 to RopeId: write w to RopeId
cannot cast f32 to RopeId: write x to RopeId
cannot cast RopeId to f32: write r to f32
cannot cast Real to f32: write y to f32
cannot cast Wide to i32: write z to i32
```

`to` and `asbits` make no brand and read none.

```ents
type RopeId = brand u32
func f(n: u32, r: RopeId, w: u64) {
  let a = n to RopeId
  let b = r to u32
  let d = r asbits u32
  let k = w to RopeId
  let l = r to f64
}
```

```errors
cannot cast u32 to RopeId with to: a brand is made and read with as
cannot cast RopeId to u32 with to: a brand is made and read with as
cannot cast RopeId to u32 with asbits: a brand is made and read with as
cannot cast u64 to RopeId with to: a brand is made and read with as
cannot cast RopeId to f64 with to: a brand is made and read with as
```

A `bool` is no number to convert to.

```ents
type RopeId = brand u32
type Flag = brand bool
func f(r: RopeId, n: u32) {
  let b = n as Flag
  let e = r as Flag
  let h = r as bool
}
```

```errors
cannot cast u32 to Flag: compare it instead (n != 0)
cannot cast RopeId to Flag: compare it instead (r != 0)
cannot cast RopeId to bool: compare it instead (r != 0)
```

```ents
type RopeId = brand u32
type Flag = brand bool
func f(g: Flag) -> u32 => (g as u32) + ((g as RopeId) as u32)
test "a flag is read as a number with as" {
  assert f(true) == 2
  assert f(false) == 0
}
```

A constant cast to a brand of a ranged type is computed as it is cast to the type, so it is a constant, and one that is not in the range is refused.

```ents
type Slot = brand u32#4
type Low = brand Slot
def three = 3 as Slot
data table: *[Slot]u32 = [10, 20, 30, 40]
data picked = [3 as Slot, 2 as Slot]
global first: Slot = 1 as Slot
func read() -> u32 => table[three] + table[0 as Slot] + table[picked[1]] + table[first]
func again() -> Low => 3 as Low
test "each is a constant" { assert read() == 100 && again() as u32 == 3 }
```

```ents
type Slot = brand u32#4
type Low = brand Slot
type Tiny = brand u8#4
type On = brand u32#1
def four = 4 as Slot
data picked = [5 as Slot, 2 as Slot]
global first: Slot = 6 as Slot
func f() -> Slot => 9 as Slot
func g() -> Low => 7 as Low
func h() -> Tiny => -1 as Tiny
func i() -> On => true as On
```

```errors
cannot cast 4 to Slot: it is 4, not below 4
cannot cast 5 to Slot: it is 5, not below 4
cannot cast 6 to Slot: it is 6, not below 4
cannot cast 9 to Slot: it is 9, not below 4
cannot cast 7 to Low: it is 7, not below 4
cannot cast -1 to Tiny: it is 255, not below 4
cannot cast true to On: it is 1, not below 1
```

A struct or an array with a range in it is made a value of its brand, and read as the type it is of, as any other. A range in the type it is cast to is one that it has: a cast tests no part.

```ents
type Span = (k: u32#4, v: u32)
type Id = brand Span
type Two = brand [2]u32#4
func made(s: Span) -> Id => s as Id
func read(i: Id) -> Span => i as Span
func wider(i: Id) -> (k: u32, v: u32) => i as (k: u32, v: u32)
func two(a: [2]u32#4) -> Two => a as Two
func known(k: u32) -> Id {
  let s = (k: k & 3, v: 9:u32)
  return s as Id
}
func same(p: (u32#4, u32)) -> (u32#8, u32) => p as (u32#8, u32)
test "a span is a brand and back" {
  assert read(made((3, 4))).k == 3 && wider(known(6)).k == 2
  assert two([1, 2])[1] == 2 && same((3, 1)).0 == 3
}
```

```ents
type Span = (k: u32#4, v: u32)
type Id = brand Span
func plain(s: (k: u32, v: u32)) -> Id => s as Id
func any(k: u32) -> Id {
  let s = (k: k, v: 9:u32)
  return s as Id
}
func pair(p: (u32, u32)) -> (u32#4, u32) => p as (u32#4, u32)
```

```errors
cannot cast (k: u32, v: u32) to Id
cannot cast (k: u32, v: u32) to Id
cannot cast (u32, u32) to (u32#4, u32)
```

## A view names its type

`view(T, p)` names what memory is read as, as `as` names a type, so it reads bytes as a brand and a brand as numbers. `p.u32` of brands would read them as numbers and name neither, and is refused, also where the brand is a part of what lies there.

```ents
type Id = brand u32
type Name = brand []u8
type Cell = brand *u32
func ids(bytes: []u8) -> []Id => view(Id, bytes)
func number(p: *Id) -> u32 => view(u32, p)[0]
func bytes(p: *[4]Id) -> *[16]u8 => view(u8, p)
func pairs(s: Name) -> []u16 => s.u16
func byte(c: Cell) -> u8 => c.u8[1]
```

```ents
type Id = brand u32
type Row = (id: Id, n: u32)
type Pt = brand (x: u32, y: u32)
func a(p: *Id) -> u8 => p.u8[0]
func b(p: *[4]Id) -> u32 => p.u32[1]
func c(p: [*]Id) -> u8 => p.u8[0]
func d(s: []Row) -> u32 => s.u8.len
func e(p: *Pt) -> u32 => p.u32[0]
func f(s: [][2]Id) -> u32 => (s).u32.len
func g(p: *[!]Id) -> u32 => p.u8.len
func h(s: []Id) -> bool => s.bool.len == 0
```

```errors
.u8 of *Id is no view: it reads Id as numbers, naming neither; view(u8, p) names them
.u32 of *[4]Id is no view: it reads Id as numbers, naming neither; view(u32, p) names them
.u8 of [*]Id is no view: it reads Id as numbers, naming neither; view(u8, p) names them
.u8 of []Row is no view: it reads Row as numbers, naming neither; view(u8, s) names them
.u32 of *Pt is no view: it reads Pt as numbers, naming neither; view(u32, p) names them
.u32 of [][2]Id is no view: it reads [2]Id as numbers, naming neither; view(u32, s) names them
.u8 of *[!]Id is no view: it reads Id as numbers, naming neither; view(u8, p) names them
.bool of []Id is no view: it reads Id as numbers, naming neither; view(bool, s) names them
```

## A name for a number has no constructor

`Count(n)` is no cast, for a name and for a brand: a conversion is written `as` or `to`, and the message says which one takes the argument.

```ents
type RopeId = brand u32
func f(n: u32) {
  let p = RopeId(n)
  let q = RopeId(3)
}
```

```errors
RopeId is u32, which has no constructor: to convert a number write x as RopeId
RopeId is u32, which has no constructor: to convert a number write x as RopeId
```

```ents
type Count = u32
type Small = u8
type Real = f64
func f(n: u64, x: f64, b: bool, m: u32) {
  let a = Count(n)
  let h = Small(3)
  let d = Count(x)
  let e = Count(b)
  let g = Real(m)
  let k = Real(x)
}
```

```errors
Count is u32, which has no constructor: to convert a number write x to Count
Small is u8, which has no constructor: to convert a number write x as Small
Count is u32, which has no constructor: to convert a number write x to Count
Count is u32, which has no constructor: to convert a number write x as Count
Real is f64, which has no constructor: to convert a number write x to Real
Real is f64, which has no constructor: to convert a number write x as Real
```

It says so whatever is given.

```ents
type Count = u32
type Second = Count
type B = bool
func f(n: u32) {
  let a = Count()
  let c = Count(1, 2)
  let g = Second(n)
  let j = B(1)
}
```

```errors
Count is u32, which has no constructor: to convert a number write x as Count
Count is u32, which has no constructor: to convert a number write x as Count
Second is u32, which has no constructor: to convert a number write x as Second
B is bool, which has no constructor: to convert a number write x as B
```

So it does for a value that is no number.

```ents
type Point = (x: i32, y: i32)
type Real = f32
enum Side { Left, Right }
func nothing() {}
func f(p: Point, s: []u8, a: [2]f64, side: Side, b: bool) {
  let c = f32(p)
  let d = f64(s)
  let e = Real(a)
  let g = f32(side)
  let h = f32(nothing())
  let i = f32(b)
}
```

```errors
f32 is a primitive type, which has no constructor: to convert a value write x as f32
f64 is a primitive type, which has no constructor: to convert a value write x as f64
Real is f32, which has no constructor: to convert a number write x as Real
f32 is a primitive type, which has no constructor: to convert a value write x as f32
f32 is a primitive type, which has no constructor: to convert a value write x as f32
f32 is a primitive type, which has no constructor: to convert a value write x to f32
```

Nor is an array made by calling its name.

```ents
type A = [3]u32
type Ids = brand [3]u32
func f() {
  let i = A(1, 2, 3)
  let g = Ids(1, 2, 3)
}
```

```errors
cannot call non-function type: [3]u32
cannot call non-function type: Ids
```

## A name is the type it names

A name that is no brand is the type it names: a `Meters` passes where a `Feet` is wanted, and either is a `u32` in arithmetic.

```ents
type Meters = u32
type Feet = u32
type Count = u32

func feet(m: Meters) -> Feet => m * 3
func count(n: u64) -> Count => n to Count
func more(c: Count) -> u32 => c + 1

test "a name is the type it names" {
  let m: Meters = 2
  let f: Feet = feet(m)
  assert f == 6
  assert feet(f) == 18
  assert count(4294967297) == 1
  assert more(count(5)) == 6
}
```

Messages say the name that was written.

```ents
type Count = u32
type Small = u8
func f(n: u64, c: Count) {
  let b = n as Count
  let k: Small = 300
  let e: Count = -1
  let x: Count = 1.5
}
```

```errors
n as Count on a u64 drops its high 32 bits: write n to Count
cannot assign int(300) to Small
cannot assign int(-1) to Count
cannot assign float(1.5) to Count
```

## A brand of a struct

A brand of a struct is made of a tuple written out of untyped constants, or of any tuple with `as`. Its fields are read and assigned as the struct's are.

```ents
type Pair = brand (a: u32, b: u32)
type Trio = brand (u32, u32, u32)

func sum(p: Pair) -> u32 => p.a + p.b
func make(a: u32, b: u32) -> Pair => (a, b) as Pair

test "a brand of a struct" {
  let x: Pair = (1, 2)
  let y: Pair = (b: 2, a: 1)
  assert sum(x) == 3 && sum(y) == 3
  let w = make(3, 4)
  let v = (a: 5, b: 6) as Pair
  let u = (7, 8) as Pair
  assert sum(w) + sum(v) + sum(u) == 33
  w.b = 10
  assert sum(w) == 13
  let (m, n) = w
  assert m == 3 && n == 10
  let q: Trio = (1, 2, 3)
  assert q.0 + q.2 == 4
}
```

A tuple written with a typed part is made one with `as`.

```ents
type Pair = brand (a: u32, b: u32)
func f(a: u32) {
  let z: Pair = (a, 2)
  let y: Pair = (a: a, b: 1)
}
```

```errors
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (a: u32, b: int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
```

A literal meets a brand inside a larger literal as it does alone (#898): a part of a tuple, an element of an array, a branch of an `if`. One written out of untyped constants is a value of the brand, whatever the other members of its set are, and the first that has a typed part is refused, where it is and as it is written.

```ents
type Pair = brand (a: u32, b: u32)
type Holds = (p: Pair, n: u32)

func first(c: bool) -> Pair => if c { (1, 2) } elif !c { (3, 4) } else { (5, 6) }
test "literals of constants for a brand, in larger literals" {
  let h: Holds = ((1, 2), 3)
  let k: [2]Pair = [(4, 1), (b: 2, a: 1)]
  let rows: [2]Holds = [((1, 2), 1), (p: (3, 4), n: 2)]
  let fill: [3]Pair = [(7, 8); 3]
  assert h.p.b + k[0].a + k[1].b + rows[1].p.a + fill[2].b == 2 + 4 + 2 + 3 + 8
  assert first(true).a == 1 && first(false).b == 4
}
```

```ents
type Pair = brand (a: u32, b: u32)
type Row = brand [2]u32
type Holds = (p: Pair, n: u32)
func take(p: [2]Pair) -> u32 => 1
func f(a: u32, c: bool) -> u32 {
  let j: Holds = ((a, 2), 3)
  let k: [2]Pair = [(a, 1), (1, 2)]
  let l: [2]Pair = [(1, 2), (a, 1)]
  let m: [3]Pair = [(a, 1), (a, 2), (1, 2)]
  let n: Pair = if c { (a, 1) } else { (1, 2) }
  let o: Holds = (if c { (1, 2) } else { (a, 1) }, 3)
  let q: [2]Holds = [((1, 2), 1), ((a, 1), 2)]
  let r: [2]Row = [[1; 2], [a; 2]]
  let s: [2]Pair = [(1:u32, 2), (b: 4, a: 3)]
  return take([(a, 1), (1, 2)])
}
```

```errors
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign [2]u32 to Row: a brand is made from typed values with as, (…) as Row
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
argument 1: cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
```

Each branch that has a typed part is refused, and a value in parentheses that is no value of the brand is said where its parentheses start, as a part of a literal is.

```ents
type Pair = brand (a: u32, b: u32)
func f(a: u32, c: bool) -> Pair => if c { (a, 1) } else { (a, 2) }
func g(c: bool, s: (a: u32, b: u32)) -> Pair => if c { (1, 2) } else { (s) }
func h(c: bool, s: (a: f32, b: u32)) -> (a: u32, b: u32) => if c { (s) } else { ((s)) }
```

```errors
cannot assign (u32, int(1)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (a: u32, b: u32) to Pair
cannot assign (a: f32, b: u32) to (a: u32, b: u32)
cannot assign (a: f32, b: u32) to (a: u32, b: u32)
```

A literal in a branch that declares a variable is refused once, with the variable's type. The released compiler looks at it a second time outside the branch, where the variable is unknown (#904).

```ents known-bug=#904
type Pair = brand (a: u32, b: u32)
type Holds = (p: Pair, n: u32)
func f(c: bool) -> u32 {
  let h: Holds = if c {
    let a: u32 = 1
    ((a, 2), 1)
  } else { ((1, 2), 3) }
  return h.n
}
```

```errors
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
```

A struct with the same fields is no value of it, and it is no value of the struct.

```ents
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
func f(p: Pair, q: Plain) {
  let w: Pair = q
  let v: Plain = p
  let u: (u32, u32) = p
}
```

```errors
cannot assign Plain to Pair
cannot assign Pair to Plain
cannot assign Pair to (u32, u32)
```

`as` makes one of the struct, and reads it as the struct.

```ents
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)

func sum(q: Plain) -> u32 => q.a + q.b
test "as makes a brand of a struct and reads one" {
  let q: Plain = (1, 2)
  let p = q as Pair
  let back = p as Plain
  let t = p as (u32, u32)
  assert sum(back) == 3
  assert t.0 == 1 && t.1 == 2
  assert p.b == 2
}
```

A brand has no constructor.

```ents
type Pair = brand (a: u32, b: u32)
func f(a: u32) {
  let p = Pair(a, a)
  let r = Pair(1, 2)
  let x = Pair(a: 1, b: 2)
}
```

```errors
Pair is a brand, which has no constructor: it is made with as, (a, a) as Pair
Pair is a brand, which has no constructor: it is made with as, (1, 2) as Pair
Pair is a brand, which has no constructor: it is made with as, (a: 1, b: 2) as Pair
```

Its name is a type's where a value is written.

```ents
type Pair = brand (a: u32, b: u32)
func f() {
  let y = Pair
}
```

```errors
'Pair' is a type; a type can only be passed for a comptime parameter
```

The tuple that `as` makes one of is given to the struct the brand is of.

```ents
type RopeId = brand u32
type Pair = brand (a: u32, b: u32)
type Named = brand (a: RopeId, b: u32)
func f(a: u32, r: RopeId) {
  let x = (a, a, a) as Pair
  let v = (r, a) as Pair
  let z = (a, a) as Named
}
```

```errors
cannot assign (u32, u32, u32) to (a: u32, b: u32)
cannot assign RopeId to u32
cannot assign u32 to RopeId
```

What is no struct is no value of it with `as` either, and `to` makes none.

```ents
type RopeId = brand u32
type Pair = brand (a: u32, b: u32)
func f(a: u32, p: Pair) {
  let y = a as Pair
  let z = p as u32
  let w = p as RopeId
  let u = [a, a] as Pair
  let t = p to (a: u32, b: u32)
  let s = (a, a) to Pair
}
```

```errors
cannot cast u32 to Pair
cannot cast Pair to u32
cannot cast Pair to RopeId
cannot cast [2]u32 to Pair
cannot cast Pair to (a: u32, b: u32) with to: a brand is made and read with as
cannot cast (u32, u32) to Pair with to: a brand is made and read with as
```

A struct has no operators, and a brand of one has none.

```ents
type Pair = brand (a: u32, b: u32)
func f(p: Pair) -> bool {
  let c = p + 1
  let o = -p
  return p == p
}
```

```errors
'+' cannot be applied to Pair and int(1): a brand is compared, never computed with; p as (a: u32, b: u32) reads it as a number, and as Pair makes one
'-' cannot be applied to Pair: a brand is compared, never computed with
'==' cannot be applied to (a: u32, b: u32) and (a: u32, b: u32)
```

A field of a brand is a brand, where the struct holds one.

```ents
type RopeId = brand u32
type Pair = brand (a: RopeId, b: u32)

func first(p: Pair) -> RopeId => p.a
test "a brand in a brand" {
  let x: Pair = (1, 2)
  x.a = 3
  let y = (first(x), 9) as Pair
  assert first(y) == 3
  assert y.b == 9
}
```

```ents
type RopeId = brand u32
type Pair = brand (a: RopeId, b: u32)
func f(p: Pair, r: RopeId) {
  let v: u32 = p.a
  p.b = r
  let h = p.c
}
```

```errors
cannot assign RopeId to u32
cannot assign RopeId to u32
no field 'c' on type Pair
```

A brand held in a struct is given as a brand is.

```ents
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
type Holds = (p: Pair, n: u32)

func total(h: Holds) -> u32 => h.p.a + h.p.b + h.n
test "a brand held in a struct" {
  let p: Pair = (1, 2)
  let i: Holds = ((1, 2), 3)
  let k: Holds = (p, 4)
  assert total(i) == 6
  assert total(k) == 7
}
```

```ents
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
type Holds = (p: Pair, n: u32)
func f(q: Plain) {
  let h: Holds = (q, 1)
  let l = (q, 1) as Holds
  let u: [2]Pair = [q, q]
}
```

```errors
cannot assign Plain to Pair
cannot cast (Plain, i32) to Holds
cannot assign Plain to Pair
```

## A brand of an array

A brand of an array is made of an array written out of untyped constants, and its elements are read and assigned as the array's are.

```ents
type Ids = brand [3]u32

func middle(i: Ids) -> u32 => i[1]
test "a brand of an array" {
  let x: Ids = [1, 2, 3]
  assert middle(x) == 2
  x[1] = 5
  assert middle(x) == 5
  assert x.len == 3
  let z: [3]u32 = [7; 3]
  let made = z as Ids
  assert middle(made) == 7
}
```

```ents
type Ids = brand [3]u32
func f(a: u32, i: Ids) -> bool {
  let y: Ids = [a, 2, 3]
  let d: [3]u32 = i
  let b = i[3]
  return i == i
}
```

```errors
cannot assign [3]u32 to Ids: a brand is made from typed values with as, (…) as Ids
cannot assign Ids to [3]u32
index 3 out of bounds for [3]u32
'==' cannot be applied to [3]u32 and [3]u32
```

An array of a brand holds values of the brand.

```ents
type RopeId = brand u32
type Row = [2]RopeId
func f(a: u32, k: RopeId, r: Row) {
  let v: Row = [a, 2]
  let n: [3]RopeId = [a; 3]
  let p: u32 = r[0]
  let t = a + r[1]
}
```

```errors
cannot assign u32 to RopeId
cannot assign u32 to RopeId
cannot assign RopeId to u32
'+' cannot be applied to u32 and RopeId: a brand is compared, never computed with; (r[1]) as u32 reads it as a number, and as RopeId makes one
```

```ents
type RopeId = brand u32
type Row = [2]RopeId

func first(r: Row) -> RopeId => r[0]
test "an array of a brand" {
  let k: RopeId = 4
  let w: Row = [1, 2]
  let u: Row = [k, 2]
  let o: [3]RopeId = [1; 3]
  let s: [3]RopeId = [k; 3]
  assert first(w) == 1 && first(u) == 4
  assert o[2] == 1 && s[1] == k
}
```

## A brand of an enum

A brand of an enum is taken apart as the enum is. A variant is a value of the enum, which `as` makes one of the brand.

```ents
enum Color { Red, Green, Grey(l: u8) }
type Shade = brand Color

func light(s: Shade) -> u8 {
  if let Red = s { return 1 }
  if let Grey(l) = s { return l }
  return 0
}
test "a brand of an enum" {
  let c: Color = Grey(9)
  let e = c as Shade
  assert light(e) == 9
  assert light(Red as Shade) == 1
  let g = e as Color
  assert light(g as Shade) == 9
}
```

```ents
enum Color { Red, Green, Grey(l: u8) }
type Shade = brand Color
func f(s: Shade, c: Color) {
  let a: Shade = Red
  let b: Shade = c
  let d: Color = s
  let h: Shade = Grey(3)
}
```

```errors
cannot assign Color to Shade
cannot assign Color to Shade
cannot assign Shade to Color
cannot assign Color to Shade
```

It compares as the enum does, with its own brand.

```ents
enum Dir { North, South }
type Way = brand Dir

func same(a: Way, b: Way) -> bool => a == b
test "a brand of an enum compares" {
  assert same(North as Way, North as Way)
  assert !same(North as Way, South as Way)
}
```

```ents
enum Dir { North, South }
type Way = brand Dir
func f(w: Way, d: Dir) -> bool {
  let a = w == North
  let c = w == d
  let j = w + 1
  return a
}
```

```errors
'==' cannot be applied to Way and Dir: a brand compares with its own brand or a constant; North as Way makes one
'==' cannot be applied to Way and Dir: a brand compares with its own brand or a constant; d as Way makes one
'+' cannot be applied to Way and int(1): a brand is compared, never computed with; w as Dir reads it as a number, and as Way makes one
```

## Brands among other values

Beside a constant a brand is the type the values settle on, and beside a value of another type they settle on none.

```ents
type RopeId = brand u32

func pick(c: bool, r: RopeId) -> RopeId => if c { r } else { 3 }
test "a brand beside constants" {
  let r: RopeId = 9
  assert pick(true, r) == 9
  assert pick(false, r) == 3
  let row = [r, 2, 3]
  assert row[1] == 2
  let g: RopeId = if r == 9 { 1 } else { 2 }
  assert g == 1
}
```

```ents
type RopeId = brand u32
type CellId = brand u32
func f(c: bool, r: RopeId, k: CellId, n: u32) {
  let d = if c { r } else { n }
  let e = [r, n]
  let g = if c { r } else { k }
}
```

```errors
branches have different types: RopeId and u32 (write a cast, as in x as T)
elements have different types: RopeId and u32 (write a cast, as in x as T)
branches have different types: CellId and RopeId (write a cast, as in x as T)
```

A tuple or an array written out of untyped constants is a constant too. Beside a value of a brand of a struct or of an array it is a value of the brand, as a number written beside a brand of a number is, and the values settle on the brand. The released compiler has them settle on the type the brand is of, and then refuses the brand (#906).

```ents known-bug=#906
type Pair = brand (a: u32, b: u32)
type Row = brand [2]u32

func pick(c: bool, p: Pair) -> Pair => if c { p } else { (1, 2) }
func sum(p: Pair) -> u32 => p.a + p.b
func last(c: bool, r: Row) -> u32 {
  let k = if c { [7; 2] } else { r }
  return k[1]
}
test "a brand of a struct or an array beside literals" {
  let p: Pair = (5, 6)
  assert sum(pick(true, p)) == 11 && sum(pick(false, p)) == 3
  let k: [2]Pair = [(1, 2), p]
  assert k[0].b == 2 && k[1].a == 5
  let named = [(b: 4, a: 3), p]
  assert named[0].a == 3
  let m: Pair = if k[1].a == 5 { p } else { (1, 2) }
  assert m.b == 6
  assert sum(if m.b == 6 { (8, 9) } else { p }) == 17
  let r: Row = [3, 4]
  let rows = [[1, 2], r]
  assert rows[0][1] == 2 && rows[1][0] == 3
  assert last(true, r) == 7 && last(false, r) == 4
}
```

So it is inside a larger value: a row of them, a field of a tuple, an `if` among the elements.

```ents known-bug=#906
type Pair = brand (a: u32, b: u32)
type Two = brand [2]Pair

test "a brand beside literals, inside larger values" {
  let p: Pair = (5, 6)
  let grid = [[(1, 2), p], [p, (3, 4)]]
  assert grid[0][0].b == 2 && grid[1][1].a == 3
  let held: [2](Pair, u8) = [((1, 2), 1), (p, 2)]
  assert held[0].0.a == 1 && held[1].0.b == 6
  let t = [p, p] as Two
  let twos = [[(1, 2), (3, 4)], t]
  assert twos[0][1].a == 3 && twos[1][0].a == 5
  let both = [if p.a == 5 { (7, 8) } else { (9, 10) }, p]
  assert both[0].a == 7
}
```

What they settle on is the brand, which is no value of the type it is of.

```ents known-bug=#906
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
func f(c: bool, p: Pair) {
  let k = [(1, 2), p]
  let s: Plain = k[0]
  let m = if c { p } else { (3, 4) }
  let n: u32 = m
}
```

```errors
cannot assign Pair to Plain
cannot assign Pair to u32
```

A literal with a typed part is no constant: it is a value of its own type, which the brand is no value of. A literal of another shape is no value of the type the brand is of, and the values settle on nothing.

```ents
type Pair = brand (a: u32, b: u32)
type Row = brand [2]u32
func f(c: bool, p: Pair, r: Row, x: u32) {
  let a = [(x, 2), p]
  let b = if c { p } else { (x, 2) }
  let d = [(1, 2, 3), p]
  let e = if c { (x: 1, y: 2) } else { p }
  let g = if c { [1, 2, 3] } else { r }
}
```

```errors
cannot assign Pair to (a: u32, b: u32)
cannot assign Pair to (a: u32, b: u32)
elements have different types: (int(1), int(2), int(3)) and Pair (give the array its type)
branches have different types: (x: int(1), y: int(2)) and Pair: give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: Row and [3]int(1|2|3): give the value its type, as in let v: T = ..., and each branch is checked against T
```

Values of two brands settle on nothing, whatever the brands are of, and with a literal beside them too.

```ents
type Pair = brand (a: u32, b: u32)
type Other = brand (a: u32, b: u32)
type Wide = brand (a: f64, b: u32)
func f(c: bool, p: Pair, o: Other, w: Wide) {
  let a = [p, o]
  let b = if c { p } else { o }
  let d = if c { p } elif p.a == 1 { (1, 2) } else { o }
  let e = [(1, 2), p, o]
  let g = [p, w]
  let h = [(p, 1), (w, 2)]
}
```

```errors
elements have different types: Other and Pair (give the array its type)
branches have different types: Other and Pair: give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: (int(1), int(2)), Other and Pair: give the value its type, as in let v: T = ..., and each branch is checked against T
elements have different types: (int(1), int(2)), Other and Pair (give the array its type)
elements have different types: Pair and Wide (give the array its type)
elements have different types: (Pair, int(1)) and (Wide, int(2)) (give the array its type)
```

A method is a call: its receiver is given as an argument is.

```ents
type RopeId = brand u32
inline func next(r: RopeId) -> RopeId => (r as u32 + 1) as RopeId
func id(r: RopeId) -> RopeId => r

test "methods of a brand" {
  let r: RopeId = 3
  assert r.next().id() == 4
  assert (5).id() == 5
}
```

## A brand among branches, and in a global

What a function gives back is a brand where each branch is one: a brand is a type of its own, and no fields fill it in order.

```ents
type Pair = brand (a: u32, b: u32)
type RopeId = brand u32

func both(c: bool, p: Pair) -> (Pair, RopeId) {
  return (if c { p } else { (1, 2) as Pair }, 1)
}
func one(c: bool) -> (Pair, RopeId) => (if c { (3, 4) as Pair } else { (5, 6) as Pair }, 2)

test "branches that are a brand, in a result" {
  let (p, r) = both(false, (7, 8))
  assert p.b == 2 && r == 1
  let (q, s) = one(true)
  assert q.a == 3 && s == 2
}
```

An `if` that gives a struct or an array is refused where each of its branches gives its value: each branch says what it is, as it does where the value is a number.

```ents
type Row = brand [3]u32
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
func f(c: bool, a: [3]u32, p: Plain, x: [3]u8) {
  let v: Row = if c { a } else { a }
  let w: Pair = if c { p } elif c { p } else { p }
  let y: [3]u32 = if c { x } else { x }
  let z: (u64, u32) = if c { p } elif c { p } else { p }
}
```

```errors
cannot assign [3]u32 to Row
cannot assign [3]u32 to Row
cannot assign Plain to Pair
cannot assign Plain to Pair
cannot assign Plain to Pair
cannot convert [3]u8 to [3]u32 implicitly: convert its fields
cannot convert [3]u8 to [3]u32 implicitly: convert its fields
cannot assign Plain to (u64, u32)
cannot assign Plain to (u64, u32)
cannot assign Plain to (u64, u32)
```

A global's value is a constant. A number made a brand with `as` is one, and so is a tuple or an array written out of constants.

```ents
type RopeId = brand u32
type Pair = brand (a: u32, b: u32)
type Row = brand [2]u32
global id: RopeId = 4 as RopeId
global made = (4 as RopeId, 5 as RopeId)
global pair: Pair = (1, 2)
global row: Row = [3, 4]

test "a global of a brand" {
  assert id == 4
  assert made.1 == 5
  assert pair.a == 1 && pair.b == 2
  assert row[1] == 4
}
```

A struct, an array or an enum cast with `as` is computed where the program runs, to a brand or to any other type: it is no value of a global.

```ents
type Pair = brand (a: u32, b: u32)
type Plain = (a: u32, b: u32)
type Row = brand [2]u32
enum Color { Red, Green }
type Shade = brand Color
global a: Pair = (1, 2) as Pair
global b = [(1, 2) as Pair, (3, 4) as Pair]
global c: (u32, u32) = Plain(1, 2) as (u32, u32)
global d: Row = [1:u32, 2:u32] as Row
global e: Shade = Red as Shade
global f = (Green as Shade, 1)
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
```

Nor is it one of data, whose values are known when the program is laid out. A number, an address or a range of data cast to its brand is.

```ents
type Pair = brand (a: u8, b: u16)
type Row = brand [2]u16
enum Color { Red, Green }
type Shade = brand Color
data a: *Pair = (1:u8, 2:u16) as Pair
data b = [(1:u8, 2:u16) as Pair, ((3:u8, 4:u16) as Pair)]
data c: *(n: u8, row: Row) = (1, [1:u16, 2] as Row)
data d: *[1]Shade = [Red as Shade]
```

```errors
data 'a' is laid out at compile time: its values must be constants
data 'b' is laid out at compile time: its values must be constants
data 'b' is laid out at compile time: its values must be constants
data 'c' is laid out at compile time: its values must be constants
data 'd' is laid out at compile time: its values must be constants
```

```ents
type Pair = brand (a: u8, b: u16)
type Hz = brand u16
type Name = brand []u8
data bytes = [1:u8, 2, 3]
data a: *Pair = (1, 2)
data b = (440:u16) as Hz
data c = [bytes[1..] as Name, "ab" as Name]
func f() -> *[2]Pair => &[(1:u8, 2:u16) as Pair, (3:u8, 4:u16) as Pair]

test "a brand in data" {
  let p = a.* as (a: u8, b: u16)
  assert p.a == 1 && p.b == 2 && b.* == 440
  assert (c[0] as []u8).len == 2 && (c[1] as []u8) == "ab"[..]
  let q = f()[0] as (a: u8, b: u16)
  assert q.a == 1 && q.b == 2
}
```

A cast that is refused has its error, and the global says nothing more of it. One whose operand is refused is still a cast.

```ents
type Pair = brand (a: u32, b: u32)
global a: Pair = 1 as Pair
global b: [2]u32 = 5 as [2]u32
global c: Pair = (1, true) as Pair
```

```errors
cannot cast i32 to Pair
cannot cast i32 to [2]u32
cannot assign bool to u32
global initializer must be a compile-time constant
```

An `if` with no `else` gives nothing, also where its branch is a value of the brand, an enum or an optional.

```ents
type Pair = brand (u16, bool)
type Bytes = brand [2]u8
type Id = brand u32#2
enum Shade { Plain, Tint(amount: u32) }
func a(x: u32, p: Pair) -> Pair { return if x > 2 { p } }
func b(x: u32) -> Pair => if x > 2 { (1, true) }
func c(x: u32) -> Bytes => if x > 2 { [1, 2] } elif x > 1 { [3, 4] }
func d(x: u32) -> [Id]u8 => if x > 2 { [1, 2] }
func e(x: u32) -> Shade => if x > 2 { Tint(x) }
func f(x: u32, p: Pair, s: Shade) {
  let q: Pair = if x > 2 { p }
  q = if x > 3 { p }
  s = if x > 4 { Plain }
}
func g(x: u32, p: Pair) -> Pair => if x > 1 { p } else { if x > 2 { p } }
func h(x: u32, p: Pair) -> Pair => if x > 1 { if x > 2 { (1, true) } } else { p }
```

```errors
cannot assign () to Pair
cannot assign () to Pair
cannot assign () to Bytes
cannot assign () to [Id]u8
cannot assign () to Shade
cannot assign () to Pair
cannot assign () to Pair
cannot assign () to Shade
cannot assign () to Pair
cannot assign () to Pair
```

An `if` whose branches all leave gives no value, so it stands where a brand goes.

```ents
type Id = brand u32
type Pair = brand (a: u32, b: u32)
func id(c: bool) -> Id {
  let i: Id = if c { return 3 } else { return 4 }
  return i
}
func pair(c: bool) -> Pair => if c { return (1, 2) } else { return (3, 4) }
func none_is_set(n: u32) -> Id {
  let i: Id = 7
  for k in n { i = if k == 1 { break } else { continue } }
  return i
}
test "each leaves" {
  assert id(true) == 3 && id(false) == 4 && none_is_set(5) == 7
  assert pair(true).a == 1 && pair(false).b == 4
}
```

## What a message names

The value a hint writes before `as` is the one written, without the parentheses around the whole of it: a name or a field as it is, and anything else in one pair.

```ents
type Flag = brand bool
type RopeId = brand u32
func f(a: bool, g: Flag, n: u32, r: RopeId, t: (x: u32)) {
  let a1 = (a) == g
  let a2 = ((n + 1)) == r
  let a3 = (t.x) == r
  let a4 = r == ((n))
  let a5 = r == (t).x
}
```

```errors
'==' cannot be applied to bool and Flag: a brand compares with its own brand or a constant; a as Flag makes one
'==' cannot be applied to u32 and RopeId: a brand compares with its own brand or a constant; (n + 1) as RopeId makes one
'==' cannot be applied to u32 and RopeId: a brand compares with its own brand or a constant; t.x as RopeId makes one
'==' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; n as RopeId makes one
'==' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; ((t).x) as RopeId makes one
```

A brand of an enum is cast to and from the enum alone, and says what an enum says of any other cast.

```ents
enum Color { Red, Green }
type Shade = brand Color
func f(n: u32, s: Shade) {
  let a1 = 1 as Shade
  let a2 = n as Shade
  let a3 = s as u32
  let a4 = s as bool
  let a5 = (n, n) as Shade
}
```

```errors
cannot cast i32 to Shade: an enum value is made by naming its variant
cannot cast u32 to Shade: an enum value is made by naming its variant
cannot cast Shade to u32: an enum is no number; take it apart with if let
cannot cast Shade to bool: an enum is no number; take it apart with if let
cannot cast (u32, u32) to Shade: an enum value is made by naming its variant
```

A number that is cast and is too large for the `i32` it is by default is named where it is written, inside the parentheses around it.

```ents
type Wide = brand i32
func f(c: bool) {
  let a: Wide = (-2147483649) as Wide
  let b = (4294967296) as Wide
  let v: Wide = if c { (-8:i32) as Wide } else { (-2147483649) as Wide }
  let w = (-2147483649) as i32
}
```

```errors
-2147483649 doesn't fit i32
4294967296 doesn't fit i32
-2147483649 doesn't fit i32
-2147483649 doesn't fit i32
```

A value of more than 40 characters, or of more than a line, is not written in what a conversion says: the fix is said in words, and `x` stands for the value.

```ents
type RopeId = brand u32
type Flag = brand bool
enum Way { Left, Up(u32) }
func f(a: u64, b: u32, w: Way, x: f64) {
  let a1 = (a + a + a + a + a + a + a + a + a + a + a + a) as RopeId
  let a2 = (b + b + b + b + b + b + b + b + b + b + b + b) as Flag
  let a3 = (if let Left = w { 1.5:f64 } elif let Up(n) = w { 2.5 }) within i16
  let a4 = (if let Left = w { x } else { 2.5 }) within i16
  let a5 = (x + x + x + x + x + x + x + x + x + x + x + x) as u8
  let a6 = (x + x + x + x + x + x + x + x + x + x + x + x) as f32
  let a7 = (a + a + a + a + a + a + a + a + a + a + a + a) as u8
  let a8 = (a + a + a + a + a + a + a + a + a + a + a + a) as bool
  let a9 = (x + x + x + x + x + x + x + x + x + x + x + x) within u8
}
```

```errors
cannot cast u64 to RopeId: write 'to' instead of 'as'
cannot cast u32 to Flag: compare it instead (x != 0)
'within i16' on an f64 has no wasm instruction: saturate to 32 bits, then to i16's range, max(min(x within i32, 32767), -32768) as i16
(if let Left = w { x } else { 2.5 }) within i16 on an f64 has no wasm instruction: saturate to 32 bits, then to i16's range, max(min((if let Left = w { x } else { 2.5 }) within i32, 32767), -32768) as i16
'as u8' on an f64 changes the kind of number: write 'to' instead of 'as'
'as f32' on an f64 rounds to f32: write 'to' instead of 'as'
'as u8' on a u64 drops its high 32 bits: write 'to' instead of 'as'
cannot cast u64 to bool: compare it instead (x != 0)
'within u8' on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min(x within u32, 255) as u8
```

A literal that is no value of a brand is refused for the brand, not for the type it is of, and so is one that is no table.

```ents
type Point = (x: i32, y: i32)
type Spot = brand Point
type Pair = brand [2]u8
type Few = brand u32#2
type Row = [Few]u8
func f(x: u8) {
  let a: Spot = [1, 2]
  let b: Spot = (1, 2, 3)
  let c: Spot = (x: 1)
  let d: Pair = (1, 2)
  let e: Pair = [1, 2, 3]
  let g: Row = (1, 2)
  let h: Row = [x, 2, 3]
  let i: [Few]u8 = [1]
}
```

```errors
cannot assign [2]int(1|2) to Spot
cannot assign (int(1), int(2), int(3)) to Spot
Spot expects 2 fields, got 1: no value for y
cannot assign (int(1), int(2)) to Pair
cannot assign [3]int(1|2|3) to Pair
cannot assign (int(1), int(2)) to Row
cannot assign [3]u8 to Row
cannot assign [1]int(1) to [Few]u8
```

## Where a brand is written

A brand is declared only as the body of a type: it is no type anywhere else.

```ents
type RopeId = brand u32
type B = (a: brand u32)
```

```errors
Line 2, col 14
```

```ents
func f(a: brand u32) -> u32 => 1
```

```errors
Line 1, col 11
```

`brand` is no keyword elsewhere: it is a name like any other.

```ents
func brand(brand: u32) -> u32 => brand + 1
test "brand is a name" {
  let brand = 2
  assert brand == 2
}
```

A type's name starts with a capital letter, a brand's too.

```ents
type brand = u32
```

```errors
Line 1, col 6
```

## A brand of `()`

It is a type of its own that holds nothing. There is one `()`, so every value of that type is one of the brand.

```ents
type Key = brand ()
type Door = (key: Key, n: u32)
func open(k: Key) -> u32 => 3
func either(c: bool, k: Key) -> Key => if c { () } else { k }
func door() -> Door => ((), 4)
test "it goes where a value goes" {
  let k: Key = ()
  assert open(k) == 3 && open(()) == 3 && open(either(true, k)) == 3
  assert door().n == 4 && sizeof(Key) == 0
}
```

```ents
type Key = brand ()
func f(k: Key) -> bool => k == k
```

```errors
'==' cannot be applied to () and ()
```

## A brand of a pointer or a slice

What it holds is read as its type holds it, with no `as`: a length, an element, a field, a loop.

```ents
type Line = brand []u8
type Point = (x: i32, y: i32)
type Spot = brand *Point
type Pen = brand *mut Point
data points = mut [Point(1, 2), Point(3, 4)]
func spaces(l: Line) -> (n: u32) {
  n = 0
  for c in l { if c == ' ' { n += 1 } }
}
func across(s: Spot) -> i32 => s.x + s.*.y
func move(p: Pen, x: i32) { p.x += x }
test "read as what they are of" {
  let line = "a b c" as Line
  assert line.len == 5 && spaces(line) == 2 && (line[2] ?? 0) == 'b'
  let spot = (&points[1]) as Spot
  assert across(spot) == 7
  let pen = (&points[1]) as Pen
  move(pen, 10)
  assert across(spot) == 17 && pen.x == 13
}
```

A part of a brand of a slice keeps the brand, and goes where the brand is wanted.

```ents
type Line = brand []u8
func word(l: Line) -> Line {
  for i, c in l {
    if c == ' ' { return l[..i] ?? l }
  }
  return l
}
test "a part of a line" {
  let first = word("one two" as Line)
  assert first.len == 3
  first = first[1..] ?? first
  assert first.len == 2 && (first[0] ?? 0) == 'n'
}
```

A slice that is no literal is made one with `as`, and a brand is read as the slice with `as`.

```ents
type Line = brand []u8
type Other = brand []u8
data text = "some text"
func len(l: Line) -> u32 => l.len
func f(s: []u8, l: Line, o: Other) -> u32 {
  let a: Line = s
  let b: []u8 = l
  let c: Line = o
  return len(text) + len(o) + len(l as []u8)
}
```

```errors
cannot assign []u8 to Line
cannot assign Line to []u8
cannot assign Other to Line
argument 1: cannot assign *[9]u8 to Line
argument 1: cannot assign Other to Line
argument 1: cannot assign []u8 to Line
```

A literal laid out for a brand is its elements, in data and after `&`; a string is one too.

```ents
type Words = brand []u32
type Line = brand []u8
type Pair = brand *[2]u32
type Point = (x: i32, y: i32)
type Spot = brand *Point
data primes: Words = [2, 3, 5, 7]
data name: Line = "a name"
data origin: Spot = (0, 7)
data lists: *[2]Words = [[1, 2], [3]]
func sum(w: Words) -> (n: u32) {
  n = 0
  for x in w { n += x }
}
func first(p: Pair) -> u32 => p[0]
test "laid out for a brand" {
  assert sum(primes) == 17 && name.len == 6 && origin.y == 7
  assert sum(lists[0]) + sum(lists[1]) == 6
  assert sum(&[1, 2, 3]) == 6 && first(&[8, 9]) == 8
  let empty: Words = &[]
  assert sum(empty) == 0
}
```

One with a part that is computed or typed is a value of its type already, which `as` makes one of the brand.

```ents
type Words = brand []u32
type Point = (x: i32, y: i32)
type Spot = brand *Point
data nums: *[3]u32 = [1, 2, 3]
func f(n: u32) -> u32 {
  let a: Words = &[1, n]
  let b: Words = &[1:u32, 2]
  let c: Words = nums
  let d: Spot = &Point(1, 2)
  let g: Words = (nums.ptr, 2)
  return a.len
}
```

```errors
cannot assign [2]u32 to Words: a brand is made from typed values with as, (…) as Words
cannot assign [2]u32#3 to Words: a brand is made from typed values with as, (…) as Words
cannot assign *[3]u32 to Words
cannot assign ([*]u32, int(2)) to Words: a brand is made from typed values with as, (…) as Words
```

```ents
type Words = brand []u32
type Point = (x: i32, y: i32)
type Spot = brand *Point
data nums: *[3]u32 = [1, 2, 3]
func f(n: u32, x: i32) -> i32 {
  let a = (&[1, n]) as Words
  let b = nums as Words
  let c = (&Point(1, 2)) as Spot
  let d = (&(1, x)) as Spot
  return (a.len + b.len) as i32 + c.y + d.y
}
test "made with as" { assert f(4, 5) == 12 }
```

A brand of a writable address is written through, and none is made of one that is read.

```ents
type Buffer = brand []mut u8
type Counter = brand *mut u32
data bytes = mut [0:u8; 4]
data counts = mut [0:u32; 2]
data fresh: Buffer = mut [1, 2, 3]
func put(b: Buffer, i: u32, v: u8) { if let p = &b[i] { p.* = v } }
func add(c: Counter) { c.* += 1 }
test "written through" {
  let buffer = bytes as Buffer
  put(buffer, 2, 7)
  put(buffer, 9, 7)
  assert bytes[2] == 7
  let counter = (&counts[1]) as Counter
  add(counter)
  add(counter)
  assert counts[1] == 2 && (fresh[1] ?? 0) == 2
}
```

```ents
type Buffer = brand []mut u8
type Pair = brand *mut [2]u8
data bytes = [0:u8; 4]
data a: Buffer = [1, 2]
data b: Pair = [1, 2]
func f(s: []u8) -> u32 {
  let c = s as Buffer
  let d = bytes as Buffer
  return c.len + d.len
}
```

```errors
a literal is constant: write `mut [1, 2]` for a Buffer
a literal is constant: write `mut [1, 2]` for a Pair
cannot cast []u8 to Buffer
cannot cast *[4]u8 to Buffer
```

Optional, a brand of an address has a `none`, and what is there is of the brand.

```ents
type Line = brand []u8
data one: Line = "one"
func len(l: ?Line) -> u32 => if let it = l { it.len } else { 0 }
func pick(i: u32) -> ?Line {
  if i == 0 { return one }
  return none
}
test "optional" {
  assert len(one) == 3 && len(none) == 0 && len("four" as Line) == 4
  assert len(pick(0)) == 3 && len(pick(1)) == 0
  assert (pick(1) ?? one).len == 3
  let l = pick(0)
  if l != none { assert l.len == 3 }
}
```

One is held where any address is: in a struct, an array, an enum, a global.

```ents
type Line = brand []u8
type Row = (text: Line, y: u32)
enum Item { Gap, Is(l: Line), Maybe(l: ?Line) }
data rows = mut [Row("first", 1), Row("second", 2)]
data items: *[4]Item = [Gap, Is("abc"), Maybe(none), Maybe("de")]
global last: Line = "last"
func len(i: Item) -> u32 {
  if let Is(l) = i { return l.len }
  if let Maybe(l) = i { return if l == none { 10 } else { l.len } }
  return 0
}
test "held by other values" {
  assert rows[0].text.len == 5 && rows[1].text.len == 6
  rows[0] = (last, 3)
  last = rows[1].text
  assert rows[0].text.len == 4 && last.len == 6
  let sum: u32 = 0
  for item in items { sum += len(item) }
  assert sum == 15
}
```

A brand of a brand is a third type.

```ents
type Line = brand []u8
type Title = brand Line
func len(t: Title) -> u32 => t.len
func f(l: Line, t: Title) -> u32 {
  let a: Line = t
  return len(l)
}
```

```errors
cannot assign Title to Line
argument 1: cannot assign Line to Title
```

## A table

A table's index is its brand's, read, written and given to `&`.

```ents
type RopeId = brand u32
type Rope = (len: u32, next: RopeId)
type Ropes = [RopeId]mut Rope
data cells = mut [Rope(0, 0), (5, 3), (7, 0), (9, 2)]
func total(ropes: Ropes, from: RopeId) -> (sum: u32) {
  sum = 0
  while from != 0 {
    let rope = ropes[from] ?? Rope(0, 0)
    sum += rope.len
    from = rope.next
  }
}
func grow(ropes: Ropes, id: RopeId) { if let rope = &ropes[id] { rope.len += 1 } }
test "a table of ropes" {
  let ropes = cells as Ropes
  assert total(ropes, 1) == 21 && total(ropes, 3) == 16 && total(ropes, 0) == 0
  grow(ropes, 2)
  grow(ropes, 4)
  assert total(ropes, 1) == 22
}
```

An index of a ranged brand is proven, and one that is loaded, computed or a loop's is too.

```ents
type Slot = brand u32#4
type Pool = (used: [Slot]bool, last: Slot)
data costs: *[Slot]u32 = [1, 2, 4, 8]
data pool: *mut Pool = mut ([false, true, false, true], 0)
func next(s: Slot) -> Slot => ((s as u32 + 1) & 3) as Slot
func total() -> (sum: u32) {
  sum = 0
  for slot, used in pool.used { if used { sum += costs[slot] } }
}
test "proven by its type" {
  assert total() == 10
  pool.used[pool.last] = true
  pool.last = next(pool.last)
  assert costs[pool.last] == 2 && costs[next(next(pool.last))] == 8 && total() == 11
  assert costs[3] == 8
}
```

What indexes one is its brand or a constant with no type, and its brand indexes nothing else.

```ents
type RopeId = brand u32
type Slot = brand u32#4
def first = 0
func f(ropes: [RopeId]mut u32, slots: *mut [Slot]u32, plain: []u32, r: RopeId, s: Slot, n: u32) -> u32 {
  ropes[n] = 1
  slots[n] = 1
  slots[4] = 1
  plain[s] = 1
  let a = ropes[1:u32] ?? 0
  let b = slots[r]
  let c = ropes[s..]
  let d = plain[r..]
  let e = ropes[first] ?? (ropes[0] ?? 0)
  return slots[first] + slots[3]
}
```

```errors
[RopeId]mut u32 is indexed by RopeId, not u32: n as RopeId makes one
[Slot]u32 is indexed by Slot, not u32: n as Slot makes one
index 4 out of bounds for *mut [Slot]u32
Slot indexes only a table that claims it, [Slot]T: s as u32#4 reads it as a number
cannot write through const slice — use []mut for mutable access
[RopeId]mut u32 is indexed by RopeId, not u32: (1:u32) as RopeId makes one
[Slot]u32 is indexed by Slot, not RopeId
[RopeId]mut u32 is indexed by RopeId, not Slot
RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number
```

A part of one starts again at 0, so it is a plain slice; the whole of one is the table.

```ents
type RopeId = brand u32
data cells = [1:u32, 2, 3, 4]
func sum(ropes: [RopeId]u32) -> (n: u32) {
  n = 0
  for id, x in ropes { n += x * (id as u32) }
}
func plain(xs: []u32) -> (n: u32) {
  n = 0
  for i, x in xs { n += x * i }
}
test "parts" {
  let ropes = cells as [RopeId]u32
  assert sum(ropes) == 20 && sum(ropes[..]) == 20
  let a: RopeId = 1
  let b: RopeId = 3
  assert plain(ropes[a..b] ?? &[]) == 3 && plain(ropes[a..] ?? &[]) == 11
}
```

```ents
type RopeId = brand u32
func f(ropes: [RopeId]u32) -> [RopeId]u32 {
  let a: [RopeId]u32 = ropes[1..] ?? ropes
  return ropes[2..] ?? []
}
```

```errors
cannot assign [RopeId]u32 to []u32
cannot assign []u32 to [RopeId]u32
cannot assign []u32 to [RopeId]u32
```

A literal laid out for a table is its elements, typed ones as well, and a table's address is no array's.

```ents
type RopeId = brand u32
type Slot = brand u32#2
data a: [RopeId]u32 = [1, 2, 3]
data b: *mut [Slot]u8 = mut "ab"
func sum(xs: [RopeId]u32) -> (n: u32) {
  n = 0
  for x in xs { n += x }
}
func both(p: *[Slot]u8) -> u8 => p[0] + p[1]
test "literals" {
  let n: u32 = 5
  assert sum(a) == 6 && sum(&[1, n]) == 6 && sum(&[n; 3]) == 15 && sum(&[]) == 0
  b[1] = 1
  assert both(b) == 'a' + 1
  let held: [Slot]u32 = [n, 7]
  assert held[1] == 7
}
```

```ents
type Slot = brand u32#2
type Other = brand u32#2
type RopeId = brand u32
data short: *[Slot]u32 = [1]
data pair = [1:u32, 2]
func f(p: *[Slot]u32, q: *[Other]u32, xs: []u32) -> u32 {
  let a: *[2]u32 = p
  let b: *[Slot]u32 = pair
  let c: *[Slot]u32 = q
  let d: [RopeId]u32 = xs
  let e: []u32 = d
  return 0
}
```

```errors
cannot assign 1 element to *[Slot]u32
cannot assign *[Slot]u32 to *[2]u32
cannot assign *[2]u32 to *[Slot]u32
cannot assign *[Other]u32 to *[Slot]u32
cannot assign []u32 to [RopeId]u32
cannot assign [RopeId]u32 to []u32
```

What claims a table is a brand of `u32`, or of a ranged one.

```ents
type Small = brand u8
type Name = u32
type Point = (x: i32, y: i32)
type A = [Small]u32
type B = [Name]u32
type C = [Point]u32
type D = [Missing]u32
```

```errors
[Small]u32 is no type: Small is a brand of u8: only a brand of u32 or u32#N indexes a table
[Name]u32 is no type: Name is no brand: a table is indexed by one, type Name = brand u32
[Point]u32 is no type: Point is no brand: a table is indexed by one, type Point = brand u32
unknown identifier 'Missing'
```

A type may hold a table of itself.

```ents
type NodeId = brand u32
type Node = (left: NodeId, right: NodeId, value: i32, inner: [NodeId]Node)
type Tree = (nodes: [NodeId]Node, root: NodeId)
data leaves = [Node(0, 0, 5, &[]), Node(0, 0, 6, &[])]
data nodes = [Node(0, 0, 0, &[]), Node(2, 3, 1, leaves as [NodeId]Node), Node(0, 0, 2, &[]), Node(0, 0, 3, &[])]
func sum(nodes: [NodeId]Node, at: NodeId) -> i32 {
  if at == 0 { return 0 }
  if let node = nodes[at] {
    return node.value + sum(nodes, node.left) + sum(nodes, node.right) + sum(node.inner, 1)
  }
  return 0
}
test "a tree in a table" {
  let tree: Tree = (nodes as [NodeId]Node, 1)
  assert sum(tree.nodes, tree.root) == 12
}
```

<!-- spec:end -->

## A constant beside a constant of a brand

A number written out beside a value of a brand is a value of the brand (2.13), also where that is a constant itself:

```ents known-bug=#929
type Port = brand u16
func pick(c: bool) -> Port => if c { 9 } else { 80 as Port }
func last(c: bool) -> Port => [9, (7:u8) as Port][1]
test "both are ports" {
  assert pick(true) as u16 == 9 && pick(false) as u16 == 80
  assert last(true) as u16 == 7
}
```

## A brand that a generic type makes

It is one brand for each list of arguments, as each of them is the type that it is: a field's name, or another name for a type that names itself, makes no other brand.

```ents
func Ix(comptime T: type) -> type => brand u32#4
type Pair = (a: u8, b: u8)
type Node = (next: ?*Node, v: u32)
type Link = (next: ?*Link, v: u32)
type I = Ix(Node)
type J = Ix(Link)
func named(i: Ix(Pair)) -> Ix((a: u8, b: u8)) => i
func round(i: I) -> J => i
func deeper(i: Ix(Ix(*Node))) -> Ix(Ix(*Link)) => i
func at(t: *[I]u8, j: J) -> u8 => t[j]
func table(t: *mut [I]u8) -> *mut [J]u8 => t
test "one brand" { assert named(3 as Ix(Pair)) as u32 == 3 }
```

A number it is given tells it apart too, as the number that it is: one below 0 is no other's, and nor is the most that a type holds.

```ents
func Ix(comptime n: i32) -> type => brand u32
func Wide(comptime n: u64) -> type => brand u32
type A = Ix(-4)
func again(x: Ix(2 - 6)) -> A => x
func other(x: A) -> Ix(4) => x
func near(x: Ix(-5)) -> A => x
func most(x: Wide(18446744073709551615)) -> Wide(0) => x
func next(x: Wide(18446744073709551615)) -> Wide(18446744073709551614) => x
```

```errors
cannot assign A to Ix(4)
cannot assign Ix(-5) to A
cannot assign Wide(18446744073709551615) to Wide(0)
cannot assign Wide(18446744073709551615) to Wide(18446744073709551614)
```

A type may have a brand of itself, in a field or behind an address. It is the same brand there as it is outside.

```ents known-bug=#971
func Ix(comptime T: type) -> type => brand u32
type Own = (i: Ix(Own), v: u32)
func at(o: Own) -> Ix(Own) => o.i
func same(o: Own, i: Ix(Own)) -> bool => o.i == i
func put(i: Ix(Own)) -> Own => (i: i, v: 1)
test "one brand" {
  let o: Own = (i: 4 as Ix(Own), v: 1)
  assert at(o) == 4 as Ix(Own)
  assert same(o, 4 as Ix(Own))
  assert !same(put(5 as Ix(Own)), o.i)
}
```

```ents known-bug=#971
func Id(comptime T: type) -> type => brand T
type Own = (i: ?*Id(Own), v: u32)
func at(o: *Own) -> ?*Id(Own) => o.i
test "one brand" { assert at(&(i: none, v: 1)) == none }
```

A type of other fields, and a brand of the same number that another type is given to, is another.

```ents
func Ix(comptime T: type) -> type => brand u32#4
type Node = (next: ?*Node, v: u32)
type Wide = (next: ?*Wide, v: u64)
func round(i: Ix(Node)) -> Ix(Wide) => i
func deeper(i: Ix(Ix(Node))) -> Ix(Ix(Wide)) => i
```

```errors
cannot assign Ix(Node) to Ix(Wide)
cannot assign Ix(Ix(Node)) to Ix(Ix(Wide))
```

A type made with functions is a type for each of them (reference 8.5), and so is a brand that is given it. The plain struct is of none, and gives a brand of its own.

```ents
func one(x: u32) -> u32 => x
func two(x: u32) -> u32 => x + 1
func Set(comptime K: type, comptime h: (K) -> u32) -> type => (n: u32, k: ?*K)
func Ix(comptime T: type) -> type => brand u32#4
type S1 = Set(u32, one)
type S2 = Set(u32, two)
type Plain = (n: u32, k: ?*u32)
type I1 = Ix(S1)
type I2 = Ix(S2)
type Again = Ix(Set(u32, one))
func other(i: I1) -> I2 => i
func plain(i: I1) -> Ix(Plain) => i
func made(i: Ix(Plain)) -> I1 => i
func behind(i: Ix(*S1)) -> Ix(*S2) => i
func table(t: *[I1]u32) -> *[I2]u32 => t
func at(t: *[I2]u32, i: I1) -> u32 => t[i]
func either(a: I1, b: I2, c: bool) -> I1 => if c { a } else { b }
func same(a: I1, b: I2) -> bool => a == b
func again(t: *[I1]u32, i: Again) -> u32 => t[i]
func either_again(a: I1, b: Again, c: bool) -> I1 => if c { a } else { b }
```

```errors
cannot assign I1 to I2
cannot assign I1 to Ix(Plain)
cannot assign Ix(Plain) to I1
cannot assign Ix(*S1) to Ix(*S2)
cannot assign *[I1]u32 to *[I2]u32
[I2]u32 is indexed by I2, not I1
branches have different types: I1 and I2
'==' cannot be applied to I1 and I2
```
