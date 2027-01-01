# Scalars

Programs of numbers, functions and control flow alone, with the errors they give. The page is one compile region: a module with no `errors` block is compiled, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## `min`, `max`, `abs` and `mul_hi`

The integer forms are a `select` on a comparison. An operand that is no plain read is kept in a local, which stands among the function's locals where the call is.

```ents
func f(a: i32, b: u32) -> i32 => max(a, b)
```

```errors
max: mismatched operands: i32 and u32 (write a cast, as in x as T)
```

```ents
func f(a: i32, b: f64) -> f64 => max(a, b)
```

```errors
an integer never becomes a float implicitly: write a to f64
```

```ents
func f(a: i32) -> i32 => max(a, 2.5)
```

```errors
float literal 2.5 meets i32: write a to f64
```

```ents
func f(a: f32) -> f32 => max(a, 2)
```

```errors
max: integer literal at f32: write 2.0
```

```ents
func f(a: bool) -> bool => max(a, true)
```

```errors
max requires a numeric type, got bool
```

```ents
func f() -> i32 => max(1, 2.5)
```

```errors
integer and float literals do not mix: write 1.0
```

```ents
func f(a: u8) -> u8 => max(a, 300)
```

```errors
max: cannot assign int(300) to u8
```

```ents
func f(a: i8) -> i8 => abs(-128:i8)
```

```errors
128 does not fit i8: a constant does not wrap. To wrap, write -128:i8
```

```ents
func f(a: u8, b: u32) -> u8 => min(a, b)
```

```errors
cannot assign u32 to u8
```

```ents
func f(a: u32) -> u32#8 => min(a, 7)
```

```ents
func f(a: u32) -> u8 => min(a, 255)
```

```ents
func f() -> i32 => abs(true)
```

```errors
abs requires a numeric type, got bool
```

```ents
func f(a: i32) -> i32 => abs(a, a)
```

```errors
abs expects 1 argument, got 2
```

```ents
func f() -> u8 => max(200, 300)
```

```errors
cannot assign int(300) to u8
```

```ents
func f() -> f32 => min(1.5, 2.5) + abs(-1.25)
```

```ents
func f(a: i64) -> i64 => max(a, 5) + min(a, 0) + abs(a)
```

```ents
func f(a: u64) -> u64 => min(a, 1) + max(a, 1) + abs(a)
```

```ents
func f(a: i32) -> i32 => min(a, 0) + max(a, 0) + min(0, a)
```

```ents
func f(a: u32) -> u32 => min(a, 1) + max(a, 1) + max(1, a)
```

```ents
global g: i32 = 1
func h() -> i32 { g += 1 return g }
func f(a: i32) -> i32 => max(g, h()) + min(h(), g) + max(g, a)
```

```ents
func f(a: i32, c: bool) -> i32 => max(a, if c { a = 3 5 } else { 2 })
```

```ents
func f(a: u8, b: u8) -> u32 => max(a, b):u32 + min(a + b, 3)
```

```ents
func f(a: u16) -> u64 => max(a, 5:u64)
```

```ents
func f(a: i8) -> i64 => min(a, 5:i64) + abs(a)
```

```ents
func f(a: f64) -> f64 => max(a, 1) 
```

```errors
max: integer literal at f64: write 1.0
```

```ents
func f(a: u32) -> u32 => abs(a + 1)
```

```ents
func f() -> i32 => abs(-2147483648)
```

```errors
cannot assign int(2147483648) to i32: write a type
```

```ents
func f(a: i32) -> i64 => mul_hi(a, 3)
```

```errors
mul_hi: cannot assign i32 to u64
cannot assign u64 to i64
```

```ents
func f(a: u64, b: u32) -> u64 => mul_hi(a, b) + mul_hi(3, 4)
```

```ents
def big = max(3, 9) * min(2, 5)
global q: u8 = max(3, 4)
func f() -> u32 => big + q
```

## Float constants

Float literals computed from literals alone are one constant; arithmetic on a variable is left to run.

```ents
func f() -> f32 => min(1.5, 2.5) + 1.25
```

```ents
func f() -> f32 => abs(-1.25) + abs(1.5)
```

```ents
func f() -> f64 => min(0.1, 0.5) + 0.2
```

```ents
func f() -> f32 => (1.5 + 1.25)
```

```ents
func f() -> f64 => min(0.1 + 0.2, 0.5)
```

```ents
func f() -> f32 => min(1.0 + 16777216.0, 5.0)
```

```errors
cannot assign float(16777217) to f32: not exactly representable
```

```ents
func f(x: f32) -> f32 => x + min(1.5, 2.5)
```

```ents
func f(x: f32) -> f32 => max(x, 1.0 + 2.0)
```

```ents
func f() -> f32 => copysign(1.5, -2.0) + sqrt(4.0)
```

```errors
cannot assign f64 to f32
```

```ents
func f() -> f64 => abs(-0.1 - 0.2)
```

```ents
func f() -> f32 => min(1.5, 2.5) * 3.0 - abs(-0.5)
```

```ents
func f() -> i32 => min(3, 4) * 3 - abs(-5)
```

```ents
func f() -> f32 => -min(1.5, 2.5)
```

```ents
func f() -> f64 => min(1.5, 2.5) / 0.3
```

## Float builtins and NaN constants

The operands of a float builtin meet at the wider type. A NaN constant keeps its sign and its payload.

```ents
def a = (0xff800001:u32) asbits f32
func f() -> f32 => a
func g() -> f32 => abs(a)
func h() -> f32 => -a
func k() -> f64 => (0xfff0000000000042:u64) asbits f64
func m() -> f32 => copysign(a, 1.0)
```

```ents
func f(x: f32, y: f64) -> f64 => sqrt(x) + sqrt(y) + copysign(x, y) + floor(2.5) + ceil(x)
```

```ents
func f(x: i32) -> f64 => sqrt(x)
```

```errors
sqrt requires a float type, got i32: write a cast
```

```ents
func f() -> f64 => sqrt(4)
```

```errors
sqrt: integer literal at f64: write 4.0
```

```ents
func f(x: f32) -> f32 => copysign(x, 2)
```

```errors
copysign: integer literal at f32: write 2.0
```

```ents
func f(x: bool) -> f32 => sqrt(x)
```

```errors
sqrt requires a float type, got bool
```

```ents
global g: f32 = -1.5
global h = abs(-2.5)
global i: f64 = copysign(3.0, -1.0)
global j = max(1.5:f32, 2.5)
func f() -> f64 => g + h + i + j
```

```ents
func f(x: f32) -> f64 => sqrt(x):f64 + nearest(x) + trunc(2.5:f32)
```

A NaN that is computed, by an operator, by a conversion between the two float types, or by `min` or `max`, has no sign and no payload that is told, so the compiler gives the canonical one, whatever its operands hold: a program is one module, whichever machine compiles it. Its bits are a number like any other, and that is what is written: nothing is left to run, since another engine may give other bits.

```ents known-bug=#938
def a = (0x7fc00001:u32) asbits f32
data sums: *[2]f32 = [a + 1.0, a / 2.0]
global sum = (a + 1.0) asbits u32
func added() -> u32 => (a + 1.0) asbits u32
func turned() -> u32 => (-(a + 1.0)) asbits u32
func widened() -> u64 => (a to f64) asbits u64
func least() -> u32 => min(a, 1.0) asbits u32
test "a NaN that is computed is the canonical one" {
  assert sums[0] asbits u32 == 0x7fc00000 && sums[1] asbits u32 == 0x7fc00000
  assert sum == 0x7fc00000 && added() == 0x7fc00000 && turned() == 0xffc00000
  assert widened() == 0x7ff8000000000000 && least() == 0x7fc00000
}
```

```ents known-bug=#938
def a = (0x7fc00001:u32) asbits f32
data one = mut [7:u8]
func f() -> u8 => one[((a + 1.0) asbits u32) & 1]
test "an index made of the bits is the one that runs" { assert f() == 7 }
```

## Exported globals and the memory

Exports are in the order they are written. A memory with no size has what the data needs.

```ents
export func a() -> u32 => frames
export global frames: u32 = 0
export memory
export "t" global total: i64 = 5
export func b() -> i64 => total
global hidden: f32 = 1.5
```

```ents
memory -0
```

```ents
memory 65536
```

```ents
memory 65537
```

```errors
memory size 65537 is more than 65536 pages, the 4 GiB a 32-bit memory addresses
```

```ents
memory -0x10
```

```errors
memory size -16 is negative: a size is a number of pages
```

```ents
export "g" global a: u32 = 1
export "g" global b: u32 = 2
```

```errors
export name 'g' is used twice: give one an explicit name, as in export "g_2" global b
```

```ents
export global f: u32 = 1
export func f2() -> u32 => 1
export "f" func k() -> u32 => 2
```

```errors
export name 'f' is used twice: give one an explicit name, as in export "f_2" func k(...)
```

```ents
export memory
export "memory" func m() -> u32 => 1
```

```errors
export name 'memory' is used twice: give one an explicit name, as in export "memory_2" func m(...)
```

```ents
memory 0x10
func f() -> u32 => 1
```

```ents
memory
func f() -> u32 => 1
```

```ents
export global a = 5
export global b = 2.5
global c: u8 = 200
export func f() -> u8 => c
```

```ents
export "test:x" global a: u32 = 1
```

```errors
export name 'test:x' begins with 'test:', which the test build gives its tests: give it another name
```

```ents
export "" global a: u32 = 1
export "" memory 1
```

```errors
export name '' is used twice: give one an explicit name, as in export "_2" memory
```

## `defer`

A deferred call runs at each way out of its block, the newest first, after the value a `return` computed.

```ents
global log: u32 = 0
func note(d: u32) { log = log * 10 + d }
func val(d: u32) -> u32 => d
func early(stop: bool) -> u32 {
  defer note(1)
  return 5 when stop
  defer val(2)
  return 6
}
```

```ents
global log: u32 = 0
func note(d: u32) { log = log * 10 + d }
func passes() {
  for i in 3 {
    defer note(i)
    continue when i == 1
    break when i == 7
    note(5)
  }
}
```

```ents
global log: u32 = 0
func note(d: u32) { log = log * 10 + d }
func branch(k: u32) -> u32 {
  let r = if k > 1 {
    defer note(1)
    k * 2
  } else {
    defer note(2)
    7
  }
  return r
}
```

```ents
global log: u32 = 0
func note(d: u32) { log = log * 10 + d }
func w(k: u32) {
  defer note(0)
  while k > 0 {
    defer note(k)
    k -= 1
    if k == 3 {
      defer note(9)
      return
    }
    do out {
      defer note(8)
      break out when k == 2
      continue when k == 4
      break when k == 5
    }
  }
}
```

```ents
func note(d: u32) {}
func f(n: u32, dirty: bool) {
  defer if dirty { note(1) }
  defer n + 1
  defer note
  defer note(1, 2)
  defer nope(1)
  defer note(true)
}
```

```errors
defer takes a call: defer f(x)
defer takes a call: defer f(x)
defer takes a call: defer f(x)
'note' expected 1 argument, got 2
unknown identifier 'nope' — did you mean 'note'?
argument 1: cannot assign bool to u32
```

```ents
func note(n: u32) {}
func too_soon(c: bool) {
  let y: u32
  defer note(y)
  return when c
  y = 2
}
```

```errors
'y' may be unassigned here: assign it on every path before reading it
```

```ents
func note(n: u32) {}
func g() -> u32 => 1
func k(c: bool) -> u32 {
  defer note(1)
  if c { return g() }
  defer note(2)
  loop {
    defer note(3)
    return 4
  }
}
```

```ents
func note(n: u32) {}
func m(c: bool) {
  defer note(1)
  if c { return }
  note(2)
  return
}
```

```ents
func note(n: u32) {}
func k(c: bool) -> u32 {
  return 1
  defer note(1)
}
func m(c: bool) {
  defer note(min(1, 2))
  defer sqrt(2.0)
}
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
'x' may be unassigned here: assign it on every path before reading it
```

```ents
func note(n: u32) {}
func a(c: bool) {
  let x: u32
  let y: u32
  defer note(x + y)
  if c {
    x = 1
    return
  }
  y = 2
  x = 3
}
func b(c: bool, n: u32) {
  let x: u32
  while n > 0 {
    defer note(x)
    n -= 1
    break when c
    x = n
  }
  loop {
    let z: u32
    defer note(z)
    break
  }
}
```

```errors
'y' may be unassigned here: assign it on every path before reading it
'x' may be unassigned here: assign it on every path before reading it
'z' may be unassigned here: assign it on every path before reading it
```

```ents
func note(n: u32) -> u32 => n
func a(c: bool, n: u32) -> u32 {
  defer note(max(n, 3))
  for i in n {
    defer note(min(i, n))
    return i when c
  }
  do {
    defer note(4)
    if c { break }
    defer note(5)
  }
  return if c { defer note(6)
    1 } else { 2 }
}
```

## A value nothing takes

A discarded value is left out where it does nothing and cannot trap; an operator that cannot trap is left out for what its operands do.

```ents
global g: u32 = 0
func note(n: u32) -> u32 => n
func a(x: u32, y: u32, f: f64) {
  x + y
  x / y
  note(x) + y
  x + note(y) * note(x)
  sqrt(f)
  (x / y) + note(1) + (y % x)
  max(note(x), y)
  g + 1
  f to u32
  x < y
  x < note(y) && y > 2
  -x
  ~note(x)
  if x > 1 { note(2) } else { 3 }
  min(x, 1)
  abs(-5)
  x as u8
}
```

## Method calls

`x.f(a)` is `f(x, a)`: what is said of it is said at the method's name.

```ents
func double(n: u32) -> u32 => n * 2
func add(a: u32, b: u32) -> u32 => a + b
func b(n: u32) -> u32 => n.double().double() + 7.double() + (4:u32).double() + n.add(3)
func c(x: f64) -> f64 => x.sqrt().min(9.5) + 2.25.sqrt()
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => n.double(1)
```

```errors
'double' expected 0 arguments after the receiver, got 1
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: i64) -> u32 => n.double()
```

```errors
receiver: cannot assign i64 to u32
```

```ents
func add(a: u32, b: u32) -> u32 => a + b
func f(n: u32) -> u32 => n.add(true)
```

```errors
argument 1: cannot assign bool to u32
```

```ents
func f(n: u32) -> u32 => n.nope(2)
```

```errors
no field 'nope' on type u32, and no function 'nope' accepts (u32, int(2))
```

```ents
func f(n: u32) -> u32 => n.nope
```

```errors
no field 'nope' on type u32
```

```ents
func double(n: u32) -> u32 => n * 2
func twice(double: u32) -> u32 => double.double()
```

```errors
no field 'double' on type u32, and 'double' here is the parameter double: u32, which is no function
```

```ents
func double(n: u32) -> u32 => n * 2
func twice(n: u32) -> u32 {
  let double: u32 = 3
  return n.double()
}
```

```errors
no field 'double' on type u32, and 'double' here is the variable double: u32, which is no function
```

```ents
func larger(max: u32) -> u32 => max.max(4)
```

```ents
func f(n: u32) -> u32 => n.min()
```

```errors
min expects 2 arguments, got 1
```

```ents
func f(n: u32) -> u32 => n.sqrt()
```

```errors
sqrt requires a float type, got u32: write a cast
```

```ents
global g: u32 = 4
def d = 5
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => g.double() + d.double() + n.g() 
```

```errors
no field 'g' on type u32, and 'g' here is the global g: u32, which is no function
```

```ents
func nothing() {}
func f(n: u32) -> u32 => n.nothing()
```

```errors
'nothing' expected 0 arguments, got 1: the receiver is one
cannot assign () to u32
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => n.double(x: 1)
```

```errors
'double' takes positional arguments
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: bool) -> u32 => n.double()
```

```errors
receiver: cannot assign bool to u32
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => 300000000000.double() + n.double
```

```errors
receiver: cannot assign int(300000000000) to u32
no field 'double' on type u32
```

```ents
func f(n: u32) -> u32 => n.max(1, 2)
```

```errors
max expects 2 arguments, got 3
```

```ents
func f(n: u32) -> u32 => n.f64()
```

```errors
.f64 views memory through a pointer: 'n' is a u32 held in a register (write n to f64 to convert it)
```

```ents
func f(n: u32) -> u32 => (n + 1).clz() + n.abs(n)
```

```errors
abs expects 1 argument, got 2
```

```ents
func nothing() {}
func f(n: u32) -> u32 => nothing(n)
```

```errors
'nothing' expected 0 arguments, got 1
cannot assign () to u32
```

```ents
def d = 5
func f(n: u32) -> u32 => n.d()
```

```errors
no field 'd' on type u32, and 'd' here is the def d: int(5), which is no function
```

```ents
func f(n: u32) -> u32 {
  for i in 3 { n.i() }
  return 7.nope() + (n + 1).zip(2.5, n, true)
}
```

```errors
no field 'i' on type u32, and 'i' here is the variable i: u32#3, which is no function
no field 'nope' on type int(7), and no function 'nope' accepts (int(7))
no field 'zip' on type u32, and no function 'zip' accepts (u32, float(2.5), u32, bool)
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => nope.double() + n.double(nope)
```

```errors
unknown identifier 'nope'
'double' expected 0 arguments after the receiver, got 1
```

```ents
func inc(n: u8) -> u8 => n + 1
func f(a: u8, b: i64) -> u32 => a.inc().inc() + a.min(b).inc() + b.max(a).clz()
```

```errors
receiver: cannot assign i64 to u8
```

```ents
func double(n: u32) -> u32 => n * 2
func f(a: u32) -> u32 {
  let b = a.double().min(a.double().double()).double().max(3.double())
  return b.abs().double()
}
```

## A call with the wrong number of arguments

Each argument that has a parameter is still checked against it, and the call has its result's type.

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => double(n, nope)
```

```errors
'double' expected 1 argument, got 2
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => n.double(nope, 1 + true)
```

```errors
'double' expected 0 arguments after the receiver, got 2
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> u32 => double(nope, 1 + true, 3)
```

```errors
'double' expected 1 argument, got 3
unknown identifier 'nope'
```

```ents
func double(n: u32) -> u32 => n * 2
func f(n: u32) -> bool => double(n, 2)
```

```errors
'double' expected 1 argument, got 2
cannot assign u32 to bool
```

```ents
func f(n: u32) -> u32 => n.min(nope, 2)
```

```errors
min expects 2 arguments, got 3
```

```ents
func f(n: u32) -> u32 => min(nope, 2, 1 + true)
```

```errors
min expects 2 arguments, got 3
```

## A call of what is no function

A variable hides a function of its name, and no builtin.

```ents
global g: u32 = 1
def d = 2
def e = 2.5
func f(a: u32, b: f64) -> u32 {
  let x = a(1)
  let y = g(2)
  let z = d(3)
  let w = e()
  let v = b(1, nope)
  return x
}
```

```errors
cannot call non-function type: u32
cannot call non-function type: u32
cannot call non-function type: int(2)
cannot call non-function type: float(2.5)
cannot call non-function type: f64
```

```ents
func f(a: u32) -> u32 {
  let min: u32 = 1
  return min(a, 2) + min
}
```

## A variable with a name of the module

A variable takes no name of a global or a def, and what is refused leaves the name with what had it. A function's name it takes.

```ents
global total: u32 = 0
func h() -> u32 {
  for total in 2 { }
  let total: u32 = 1
  return total
}
```

```errors
'total' is already declared: a loop variable cannot reuse the name of a global (first declared at 1:8)
'total' is already declared in this scope (first declared at 1:8)
```

```ents
def d = 1
func size() -> u32 => 4
func h() -> u32 {
  let size: u32 = 1
  let d: u32 = 2
  for size in 2 { }
  for d in 2 { }
  return size
}
```

```errors
'd' is already declared in this scope (first declared at 1:5)
'size' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 4:7)
'd' is already declared: a loop variable cannot reuse the name of a def (first declared at 1:5)
```

```ents
global total: u32 = 0
func size() -> u32 => 4
func h(total: u32, size: u32) -> u32 => total + size
```

```ents
func h(a: u32) -> u32 {
  let a: u32 = 1
  for a in 2 { }
  for i in 2 { let i: u32 = 2 }
  for i in 2 { }
  if a > 1 { let b: u32 = 1 }
  let b: u32 = 2
  return a + b
}
```

```errors
'a' is already declared in this scope (first declared at 1:8)
'a' is already declared: a loop variable cannot reuse the name of a parameter (first declared at 1:8)
'i' is already declared in this scope (first declared at 4:7)
```

```ents
func h(a: u32) -> u32 {
  let max: u32 = 1
  let u32: u32 = 2
  let sqrt = 2.0
  return max + max(1, 2)
}
```

```ents
global total: u32 = 0
func h() -> u32 {
  if true { let total: u32 = 1 }
  let x = total
  return x
}
```

```errors
'total' is already declared in this scope (first declared at 1:8)
```

## Nested functions

A nested function is a function of the module, after the one that declares it. It takes the variables it uses after its own parameters, in the order they are declared, and gives back the ones it assigns after its own result. A call that takes some back is a block in the middle of an expression, and flat as a statement.

```ents
func order() -> u32 {
  let n: u32 = 1
  func bump() -> u32 {
    n += 1
    return n
  }
  func show(a: u32) -> u32 => a * 100 + n
  return show(bump()) * 10 + n
}
```

```ents
func f() -> u32 {
  let x: u32
  func put() { x = 1 }
  put()
  return x
}
```

```errors
'x' may be unassigned here: a nested function captures it where the function is declared, so assign it before that
```

```ents
func f() -> u32 {
  let x: u32
  func get() -> u32 => x
  x = 2
  return get()
}
```

```errors
'x' may be unassigned here: a nested function captures it where the function is declared, so assign it before that
```

```ents
global seen: u32 = 0
func later() -> u32 {
  let n: u32 = 0
  func bump() { n += 10 }
  func work() -> u32 {
    defer bump()
    n += 1
    return n
  }
  let r = work()
  return r * 100 + n
}
```

```ents
func steps(n: u32) -> u32 {
  let count: u32 = 0
  func step(k: u32) {
    if k == 0 { return }
    count += 1
    if k % 2 == 0 { step(k / 2) } else { step(k - 1) }
  }
  func tens(k: u32) -> u32 => k * 10
  step(n)
  count = tens(count) / 10
  return count
}
```

```ents
func a(p: u32, q: u32, r: u32) -> u32 {
  let x: u32 = 1
  let y: u32 = 2
  func g() -> u32 {
    y = y + r
    return x + p
  }
  func h(k: u32) -> u32 {
    let z = g() + k
    x = z
    return z
  }
  g()
  let w = h(3) + g()
  if h(1) > 2 { return g() }
  return w + x + y
}
```

```ents
func f(n: u32) -> u32 {
  func(x: u32) -> u32 => x + 1
  for i in n {
    func stop() { break }
    func next() { continue }
  }
  func outer() -> u32 {
    func inner() -> u32 => 1
    return inner()
  }
  return outer()
}
```

```errors
a function declared in a function body needs a name: func name(x: T) -> R => ...
cannot break out of a nested function
cannot continue out of a nested function
a nested function cannot declare a function: declare 'inner' before 'outer', in the function around it
```

```ents
func parity(n: u32) -> bool {
  func even(k: u32) -> bool => if k == 0 { true } else { odd(k - 1) }
  func odd(k: u32) -> bool => if k == 0 { false } else { even(k - 1) }
  return even(n)
}
func f(n: u32) -> u32 {
  let a = twice(n)
  func twice(x: u32) -> u32 => x * 2
  let b = twice(n)
  if n > 3 {
    func half(x: u32) -> u32 => x / 2
  }
  return half(a + b)
}
```

```errors
'odd' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it
'twice' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it
'half' is seen only in the block it is declared in
```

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
'total' is already declared: a nested function cannot reuse the name of a global (first declared at 1:8)
'size' is already declared: a nested function cannot reuse the name of a function of the module (first declared at 2:6)
'n' is already declared: a nested function cannot reuse the name of a parameter (first declared at 3:8)
'keep' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 8:10)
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
'step' is already declared in 'g': a nested function's name is its own in the whole function that declares it (first declared at 3:10)
'tick' is already declared in 'g': a nested function's name is its own in the whole function that declares it (first declared at 7:10)
```

```ents
func f(x: u32) -> u32 {
  func g(x: u32) -> u32 => x + 1
  return g(x)
}
```

```errors
'x' is already declared: a parameter of a nested function cannot reuse the name of a parameter (first declared at 1:8)
```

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
func f(x: u32) -> u32 {
  func inc(y: u32) -> u32 => y + 1
  let g = inc
  return inc + 1
}
```

```errors
'inc' is a nested function: it can only be called
'inc' is a nested function: it can only be called
```

```ents
func passes(n: u32) -> u32 {
  let runs: u32 = 0
  func stop() { n = 0 }
  for i in n {
    runs += 1
    stop()
  }
  return runs
}
```

```ents
func f(n: u32) -> u32 {
  for i in n {
    func bad() { i = 3 }
    func ok() -> u32 => i
    bad()
  }
  return 1
}
```

```errors
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
```

```ents
func area(w: u32, h: u32) -> u32 {
  func double(x: u32) -> u32 => x * 2
  func max(a: u32, b: u32) -> u32 => a
  return w.double() * h + max(w, h)
}
```

```ents
func f(c: bool) -> u32 {
  let x: u32
  let y: u32 = 1
  func both() -> u32 {
    x = y
    return x
  }
  if c { return both() + x }
  return y
}
```

```errors
'x' may be unassigned here: a nested function captures it where the function is declared, so assign it before that
```

```ents
func f(a: u32) -> f64 {
  let s: f64 = 1.5
  let b: i64 = 2
  func mix(k: u8) -> f64 {
    b += a to i64
    s = s * 2.0
    return s + b to f64 + k to f64
  }
  mix(1)
  let t = mix(2) + mix(3)
  return t
}
```

```ents
func f(a: u32) -> u32 {
  func unused() -> u32 => a
  func nothing() {}
  nothing()
  return a
}
```

```ents
func f(a: u32) -> u32 {
  func w() -> u32 {
    a = 5
    return 1
  }
  let b = a + w() + a
  a += w()
  return w().max(a) + b
}
```

```ents
func f(c: bool, a: u32) -> u32 {
  let x: u32 = 1
  let y: u32 = 2
  func g() -> u32 {
    if c { x += a } else { y += 1 }
    return x + y
  }
  func h() {
    if c { return }
    for i in a {
      x += g()
      continue when x > 100
      y = 0
    }
  }
  h()
  return g() + x.min(g())
}
```

```ents
func f(n: u32) -> u32 {
  let t: u32 = 0
  func add(k: u32) { t += k }
  func loops() {
    for i in n {
      add(i)
      n = 0
    }
    for j in t { add(j) }
  }
  loops()
  for i in t { add(1) }
  return t
}
```

```ents
func f(n: u32) -> u32 {
  func fact(k: u32) -> u32 => if k < 2 { 1 } else { k * fact(k - 1) }
  func sum(k: u32) -> u32 {
    return 0 when k == 0
    n += 1
    return k + sum(k - 1)
  }
  return fact(n) + sum(n)
}
```

```ents
func f(n: u32) -> u32 {
  func g() -> u32 => 1
  let g: u32 = 2
  func n() {}
  func h(m: u32, m: u32) -> u32 => g
  let k = h(1)
  return g() + nope
}
```

```errors
'g' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 2:8)
'n' is already declared: a nested function cannot reuse the name of a parameter (first declared at 1:8)
parameter 'm' is declared twice
'g' is a nested function: it can only be called
'h' expected 2 arguments, got 1
unknown identifier 'nope'
```

```ents
func f(n: u32) -> u32 {
  loop {
    func stop() { break }
    func skip() -> u32 {
      loop { break }
      do out { break out }
      return 1
    }
    return skip()
  }
}
```

```errors
cannot break out of a nested function
```

```ents
global g: u32 = 5
def d = 3
func f(n: u32) -> u32 {
  let acc: u32 = 0
  func step(k: u32) -> u32 {
    acc += k * d
    g += 1
    return acc + g
  }
  defer step(1)
  while n > 0 {
    n -= 1
    acc = step(n) + acc
  }
  return acc + step(2)
}
```

```ents
func f() -> u32 {
  func keep() -> u32 => 1
  func keep() -> u32 => 2
  if true { func keep() -> u32 => 3 }
  if true { func other() -> u32 => 3 }
  if true { func other() -> u32 => 3 }
  let other: u32 = 1
  return keep()
}
```

```errors
'keep' is already declared: a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
'keep' is already declared: a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
'other' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 5:18)
'other' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 5:18)
```

```ents
func f() -> u32 {
  func h() -> u32 => 1
  func g() -> u32 {
    let h: u32 = 2
    return h
  }
  return g()
}
```

```errors
'h' is already declared in this scope (first declared at 2:8)
```

## Declarations in a test

A test's functions are nested functions of the test, and its defs are seen from their declaration on. A group's are seen by the tests in it that follow them; its variables never have a value.

```ents
def wide = 3
test "a test's def is seen from its declaration on" {
  let before: u32 = wide
  def wide = 10
  assert before == 3
  assert wide == 10
}
test "next" { assert wide == 3 }
```

```ents
test "g" {
  let seen: u32 = 0
  func see(x: u32) { seen += x }
  see(2)
  see(3)
  assert seen == 5
}
```

```ents
test "a" {
  func is_even(n: u32) -> bool => if n == 0 { true } elif n == 1 { false } else { is_even(n - 2) }
  func is_odd(n: u32) -> bool => !is_even(n)
  assert is_even(10)
  assert !is_odd(4)
}
test "b" {
  func is_even(n: u32) -> bool => n % 2 == 0
  assert is_even(6)
}
```

```ents
test "a" {
  func helper() -> u32 => 1
  assert helper() == 1
}
test "b" {
  assert helper() == 1
}
export func use() -> u32 => helper()
```

```errors
unknown identifier 'helper'
unknown identifier 'helper'
```

```ents
test "p" {
  let x: u32 = 4
  func double(x: u32) -> u32 => x * 2
  assert double(x) == 8
}
```

```errors
'x' is already declared: a parameter of a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
```

```ents
def size = 4
func hash(k: u32) -> u32 => k
global g: u32 = 0
test "what a test cannot declare" {
  func size() -> u32 => 4
  func g() -> u32 => 4
  func hash(k: u32) -> u32 => 0
  func twice(x: u32) -> u32 => x * 2
  func twice(x: u64) -> u64 => x * 2
  test "nested" {
    func twice(x: u32) -> u32 => x
    assert twice(1) == 1
  }
}
```

```errors
'size' is already declared: a function declared in a test cannot reuse the name of a def (first declared at 1:5)
'g' is already declared: a function declared in a test cannot reuse the name of a global (first declared at 3:8)
'hash' is already declared: a function declared in a test cannot reuse the name of a function of the module (first declared at 2:6)
'twice' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 8:8)
'twice' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 8:8)
```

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
a test that holds tests runs only them: move this statement into a test of its own
'base' is a variable of the group "rectangles", whose statements are never run (12.3): a function declared at its top cannot use it
'base' is a variable of the group "rectangles", whose statements are never run (12.3): a test nested in it cannot use it
```

```ents
test "group" {
  test "inner" {
    assert late() == 1
    assert d == 2
  }
  func late() -> u32 => 1
  def d = 2
  test "after" {
    assert late() == 1
    assert d == 2
    func late() -> u32 => 2
    def d = 3
    func mine() -> u32 => d
    assert mine() == 3
  }
}
```

```errors
unknown identifier 'late'
unknown identifier 'd'
'late' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 6:8)
```

```ents
test "t" {
  def a = 1
  def a = 2
  let b: u32 = 1
  def b = 2
  def c = 3
  let c: u32 = 4
  func f() -> u32 => 1
  def f = 2
  def h = 5
  func h() -> u32 => 1
  assert a + b + c == 6
}
```

```errors
'c' is already declared in this scope (first declared at 6:7)
'h' is already declared: a function declared in a test cannot reuse the name of a def (first declared at 10:7)
```

```ents
test "t" {
  func () -> u32 => 1
  func a() -> u32 {
    func b() -> u32 => 1
    return b()
  }
  func gen(comptime T: type, x: T) -> T => x
  inline func sq(x: u32) -> u32 => x * x
  loop {
    func stop() { break }
    break
  }
  assert a == 1
}
```

```errors
a function declared in a test needs a name: func name(x: T) -> R => ...
a nested function cannot declare a function: declare 'b' before 'a', in the test around it
a generic function is declared at module level, not inside a test
an inline function is declared at module level, not inside a test
cannot break out of a nested function
'a' is a nested function: it can only be called
```

```ents
test "outer" {
  def n = 2
  func twice(x: u32) -> u32 => x * n
  test "mid" {
    def m = 3
    func thrice(x: u32) -> u32 => twice(x) + x * (m - n)
    test "leaf" {
      let v: u32 = 5
      func add(x: u32) { v += thrice(x) }
      add(1)
      assert v == 8
    }
    test "leaf 2" {
      assert thrice(2) == 6 && twice(2) == 4 && m + n == 5
    }
  }
}
```

```ents
test "g" {
  let v: u32 = 1
  test "leaf" {
    v = 2
    let v: u32 = 3
    func v() {}
  }
  func f() { v = 2 }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a test nested in it cannot use it
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 5:9)
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
```

```ents
test "g" {
  func helper() -> u32 => 1
  test "leaf" {
    let helper: u32 = 3
    assert helper == 3
  }
  test "leaf 2" {
    def helper = 4
    assert helper == 4
  }
}
```

```errors
'helper' is already declared in this scope (first declared at 2:8)
```

## Names in a test

A nested function's name is its own in its whole test, and a group's function is no name for a variable of a test in it.

```ents
func f() -> u32 {
  func keep() -> u32 => 1
  func keep() -> u32 => 2
  if true { func keep() -> u32 => 3 }
  if true { func other() -> u32 => 3 }
  if true { func other() -> u32 => 3 }
  let other: u32 = 1
  return keep()
}
```

```errors
'keep' is already declared: a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
'keep' is already declared: a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
'other' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 5:18)
'other' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 5:18)
```

```ents
test "t" {
  func keep() -> u32 => 1
  let keep: u32 = 1
  if true { func other() -> u32 => 3 }
  if true { func other() -> u32 => 3 }
  let other: u32 = 1
  for keep in 3 {}
  assert late() == 1
  if true { assert other() == 1 }
  func late() -> u32 => 1
}
```

```errors
'keep' is already declared in test "t": a nested function's name is its own in the whole test that declares it (first declared at 2:8)
'other' is already declared in test "t": a nested function's name is its own in the whole test that declares it (first declared at 4:18)
'other' is already declared in test "t": a nested function's name is its own in the whole test that declares it (first declared at 4:18)
'keep' is already declared in test "t": a nested function's name is its own in the whole test that declares it (first declared at 2:8)
'late' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it
cannot call non-function type: u32
```

```ents
test "g" {
  let x: u32 = nope
  assert 1
  nope2()
  def d = nope3
  func f() -> u32 => nope4
  test "leaf" { assert d == 1 }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
unknown identifier 'nope'
condition must be bool, not int(1)
unknown identifier 'nope2'
unknown identifier 'nope3'
unknown identifier 'nope4'
```

```ents
def d = 1
test "g" {
  def d = 2
  func f() -> u32 => d
  def d = 3
  test "leaf" {
    assert f() == 2 && d == 3
    def d = 4
    assert f() == 2 && d == 4
  }
  test "leaf 2" { 
    let d: u32 = 5
    assert d == 5
    let f: u32 = 1
  }
}
test "after" { assert d == 1 }
```

```errors
'd' is already declared in this scope (first declared at 5:7)
'f' is already declared in this scope (first declared at 4:8)
```

```ents
test "g" {
  func f() -> u32 => 1
  test "a" {
    test "b" {
      func f() -> u32 => 1
      func g() -> u32 => f()
      assert g() == 1
    }
    func g() -> u32 => 2
  }
  test "a" {
    assert f() == 1
  }
}
test "g" {
  func f() -> u32 => 2
  assert f() == 2
}
```

```errors
'f' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 2:8)
```

```ents
test "t" {
  let n: u32 = 3
  func bump() { n += 1 }
  defer bump()
  for i in n { bump() }
  assert n == 6
  func max(a: u32, b: u32) -> u32 => a
  assert max(1, 2) == 1
  assert unknown == 1
}
```

```errors
unknown identifier 'unknown'
```

## A named result

One named result is a variable of a block body, with no value at first. A bare `return` and the end of the body give it back, and it has to be assigned on every path there.

```ents
func f(n: u32) -> (total: u32) {
  total = 0
  for i in n { total += i }
}
func g() -> u32 => f(4)
func h() -> u32 => f(4).total
```

```errors
no field 'total' on type u32
```

```ents
func f(n: u32) -> (total: u32) {
  return 7 when n == 0
  total = n
  return when n == 1
  total += 1
}
```

```ents
func f(n: u32) -> (total: u32) {
  if n > 2 { total = 1 }
}
```

```errors
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(n: u32) -> (total: u32) {
  return when n > 2
  total = 1
}
```

```errors
'total' may be unassigned here: assign it on every path before returning
```

```ents
def d = 1
global g: u32 = 0
func f(n: u32) -> (n: u32) { n = 1 }
func f2(n: u32) -> (d: u32) { d = 1 }
func f3(n: u32) -> (g: u32) { g = 1 }
func f4(n: u32) -> (f: u32) { f = 1 }
func f5(n: u32) -> (x: u32) {
  let x: u32 = 2
  x = 1
}
```

```errors
result 'n' is already a parameter
'd' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
'x' is already declared in this scope (first declared at 7:21): 'x' is a named result; assign it, x = …
```

```ents
func f(n: u32) -> (total: u32) => n
func g(n: u32) -> (total: u32) => total
```

```errors
unknown identifier 'total'
```

```ents
func f(n: u32) -> (total: u32) {
  total = n
  defer bump()
  return
}
global c: u32 = 0
func bump() { c += 1 }
func g(n: u32) -> (r: f64) {
  r = 1.5
  while n > 0 {
    n -= 1
    r *= 2.0
    return when r > 100.0
  }
}
```

```ents
func f(n: u32) -> (total: u32) {
  total = n
  func add(k: u32) { total += k }
  func inner() -> (v: u32) {
    v = total
    add(v)
  }
  return inner() + total
}
```

```ents
func f(n: u32) -> (total: u8) {
  total = 255
  total += n as u8
}
func g() -> (ok: bool) { ok = true }
func h() -> (r: ()) { }
func k() -> (r: u32) { loop { } }
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

## A named result's name

It is no parameter's and no def's, and a nested function's is none of a variable it could use.

```ents
func f(n: u32) -> (total: u32) {
  for total in 3 { }
  func total() { }
  total = 1
}
```

```errors
'total' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 1:20)
'total' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 1:20)
```

```ents
func f(n: u32) -> u32 {
  let v: u32 = 1
  func g(k: u32) -> (v: u32) { v = k }
  func h(k: u32) -> (k: u32) { k = 1 }
  func i(k: u32) -> (n: u32) { n = 1 }
  func j(k: u32) -> (g: u32) { g = 1 }
  return g(1)
}
```

```errors
'v' is already declared: a result of a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
result 'k' is already a parameter
'n' is already declared: a result of a nested function cannot reuse the name of a parameter (first declared at 1:8)
'g' is already declared: a result of a nested function cannot reuse the name of a nested function in scope (first declared at 3:8)
```

A named result is a local in a block alone. With a single expression for a body it declares nothing, so it may have a name in scope, and the name in the body is the one in scope.

```ents
export func f(a: u32) -> u32 {
  let y: u32 = a
  func first(p: u32) -> (x: u32, y: u32) => (p, y)
  func second(q: u32) -> (x: u32, y: u32) => (x: q, y: y)
  let t = second(first(1).x)
  return t.x + t.y
}

test "the y in the bodies is the one of f" {
  assert f(5) == 6
}
```

```ents
func f(n: u32) -> (total: u32) {
  total = 1
  defer note(total)
  total = 2
}
func note(x: u32) { }
func g(n: u32) -> (total: u32) {
  defer note(total)
  total = 2
}
func h(n: u32) -> (total: u32) {
  if n > 1 {
    total = 2
    return
  }
  return when n == 0
  total = 3
}
```

```errors
'total' may be unassigned here: assign it on every path before returning
```

```ents
test "t" {
  func f() -> (r: u32) { r = 1 }
  let r: u32 = f()
  func g() -> (r: u32) { r = 1 }
  assert r == 1
}
```

```errors
'r' is already declared: a result of a nested function cannot reuse the name of a variable in scope (first declared at 3:7)
```

## A loop owns its condition and its count

A `break` there leaves the loop, and a `continue` in a count computes the count again.

```ents
func condition(c: bool) -> u32 {
  let x: u32
  loop {
    while if c { break } else { x = 1 false } {}
    return 1
  }
  return 2
}
```

```ents
func iterable(c: bool) -> u32 {
  let y: u32 = 0
  loop {
    for i in 1 + if c { break } else { y = 1 0 } { y += 1 }
    return y
  }
  return 2
}
```

```ents
func iterable(c: bool, n: u32) -> u32 {
  let y: u32 = 0
  for i in if c { continue } else { n } { y += 1 }
  while if c { continue } else { y < 9 } { y += 1 }
  return y
}
```

```ents
func f(c: bool, n: u32) -> u32 {
  let y: u32 = 0
  for i in 3 {
    for j in if c { break } else { n } { y += 1 }
    y += 10
  }
  return y
}
```

```ents
func f(c: bool, n: u32) -> u32 {
  let y: u32
  for i in if c { break } else { n } { y = 1 }
  return 1
}
```

## Inline functions

A call of an inline function is its body where the call is, each argument in the local of its parameter. A `return` before the body's end leaves a block around it; with none, the body's instructions stand side by side. An inline function that calls itself is refused.

```ents
global total: u32 = 0
inline func square(x: i32) -> i32 => x * x
inline func add(n: u32) { total += n }
inline func unused(n: u32) -> u32 => n
export func f(a: i32) -> i32 {
  return square(a + 1)
}
export func g(a: u32, b: u32) {
  add(a)
  add(b * 2)
}
```

```ents
inline func clamp(x: i32, lo: i32, hi: i32) -> i32 {
  return lo when x < lo
  return hi when x > hi
  return x
}
func level(raw: i32) -> i32 => clamp(raw / 4, 0, 255)
func two(a: i32, b: i32) -> i32 {
  let first = clamp(a, 1, 2)
  let second: i32 = 5
  return first + clamp(b, 3, 4) * clamp(second, 5, 6)
}
```

```ents
inline func inc(n: u32) -> u32 => n + 1
inline func twice(x: u32) -> u32 => inc(inc(x))
inline func both(x: u32) -> u32 {
  let a = twice(x)
  let b = inc(a)
  return a + b
}
func f(y: u32) -> u32 {
  let before: u32 = 1
  let r = both(y)
  let after: u32 = 2
  return r + before + after + y.inc()
}
```

```ents
global log: u32 = 0
func note(x: u32) { log += x }
inline func sum(n: u32) -> u32 {
  let t: u32 = 0
  defer note(t)
  for i in n {
    continue when i == 2
    t += i
    break when t > 100
  }
  return t
}
func f(n: u32) -> u32 {
  let r: u32 = 0
  for k in 3 { r += sum(n + k) }
  return r
}
```

```ents
inline func a(n: u32) -> u32 => if n == 0 { 0 } else { a(n - 1) }
inline func even(n: u32) -> bool => if n == 0 { true } else { odd(n - 1) }
inline func odd(n: u32) -> bool => if n == 0 { false } else { even(n - 1) }
inline func three(n: u32) -> u32 => four(n)
inline func four(n: u32) -> u32 => five(n)
inline func five(n: u32) -> u32 => three(n)
func plain(n: u32) -> u32 => user(n)
inline func user(n: u32) -> u32 => plain(n)
```

```errors
inline 'a' calls itself: its body would be put in at its own calls without end; declare it without inline
inline 'even' calls itself through 'odd': its body would be put in at its own calls without end; declare it without inline
inline 'three' calls itself through 'four', 'five': its body would be put in at its own calls without end; declare it without inline
```

```ents
export inline func twice(x: u32) -> u32 => x * 2
inline func named(x: u32) -> (r: u32) {
  r = x
  return when x > 5
  r += 1
}
export func f(x: u32) -> u32 => twice(x) + named(x)
test "t" {
  assert twice(2) == 4
  assert named(1) == 2 && named(9) == 9
}
```

```ents
inline func pick(c: bool, a: u32, b: u32) -> u32 {
  if c { return a }
  return b
}
inline func nothing() { }
inline func early(c: bool) {
  return when c
  nothing()
}
func f(c: bool, x: u32) -> u32 {
  nothing()
  early(c)
  pick(c, 1, 2)
  return pick(!c, x, pick(c, x + 1, x + 2))
}
```

```ents
inline func wide(x: u64, y: f64) -> u64 {
  let t: u64 = x + 1
  let u: f64 = y * 2.0
  return t + (u to u64)
}
func f(a: u32, x: u64) -> u64 {
  let i: u32 = a
  let d: f64 = 1.5
  let w = wide(x, d)
  let j: u64 = w
  return j + min(wide(j, d), wide(w, 2.5))
}
```

```ents
inline func get(x: u8) -> u8 => x + 1
inline func cmp(a: i8, b: i8) -> bool => a < b
func f(a: u8, b: u32) -> u32 => get(a) + get(b as u8) + (if cmp(-1, 3) { 1 } else { 0 })
```

One that nothing calls leaves nothing in the module, no literal of its body either. Nor does one that only such a function calls, or only a generic that nothing asks for.

```ents
inline func name(k: u32) -> []u8 => if k == 0 { "nobody" } else { other() }
inline func other() -> []u8 => "another"
inline func of(k: u32) -> *[2]u32 => &[k, 2]
func wrapped(comptime T: type, x: T) -> []u8 => name(1)
inline func here() -> []u8 => "here"
func used() -> []u8 => "used"
export func f() -> []u8 => here()
```

```ents same-wasm
inline func here() -> []u8 => "here"
func used() -> []u8 => "used"
export func f() -> []u8 => here()
```

So a program whose only data is such a literal has none, and no memory for it.

```ents
inline func name() -> []u8 => "nobody"
export func f() -> u32 => 1
```

```ents same-wasm
export func f() -> u32 => 1
```

What only a test takes in lies after the program's data.

```ents
inline func name() -> []u8 => "nobody"
data own = [1:u8, 2]
func used() -> []u8 => "used"
test "the program's data is the first" {
  assert name().len == 6
  assert (name().ptr as u32) > (own as u32) && (name().ptr as u32) > (used().ptr as u32)
}
```

## The order of a function's locals

A function's locals are in the order a walk of its body finds them: a `let`'s variable, then what its value keeps; a loop's count, then its variable. The locals of a body put in at a call go where a `let` written at the call would be declared: before the first variable declared after it.

```ents
func g(a: u32) -> u32 => a
func f(a: u32) -> u32 {
  let m = min(g(a + 1), g(a * 2))
  let k = max(g(m * 2), a + 3)
  return m + k
}
```

```ents
func g(a: u32) -> u32 => a
func f(a: u32) -> u32 {
  let t: u32 = 0
  for i in min(g(a), g(a + 1)) { t += i }
  return t
}
```

```ents
func g(a: u32) -> u32 => a
inline func low(x: u32, y: u32) -> u32 {
  let m = min(g(x), g(y))
  let z = m + 1
  return max(g(z), g(m))
}
func f(a: u32) -> u32 {
  let p: u32 = 1
  let q = low(a, p)
  let r = min(g(q), g(p))
  return q + r
}
```

```ents
inline func tri(n: u32) -> u32 {
  let t: u32 = 0
  for i in n + 1 { t += i }
  return t
}
func f(a: u32) -> u32 {
  let s: u32 = 0
  for j in a + 2 { s += tri(j) }
  for k in a + 3 { s += k }
  return s + tri(a)
}
```

```ents
inline func sq(x: u32) -> u32 => x * x
func f(a: u32, c: bool) -> u32 {
  let u = sq(a) + sq(a + 1)
  let v: u32 = 3
  let w = if c { sq(u) } else { sq(v) }
  return w
}
```

```ents
inline func sq(x: u32) -> u32 => x * x
inline func quad(x: u32) -> u32 {
  let h = sq(x)
  return sq(h)
}
func f(a: u32) -> u32 {
  let y: u32
  y = quad(a)
  let z = quad(quad(y))
  return z
}
```

## Inline functions among the rest

In loops, deferred calls, nested functions and tests, and of narrow types.

```ents
global hits: u32 = 0
inline func bump(by: u32) -> u32 {
  hits += by
  return hits
}
func f(n: u32) -> u32 {
  let t: u32 = 0
  func add(k: u32) { t += bump(k) }
  defer bump(1)
  for i in bump(n) { add(i) }
  while bump(0) < 9 { add(1) }
  return t + n.bump().bump()
}
```

```ents
inline func pick(c: bool, a: u32, b: u32) -> (r: u32) {
  return a when c
  return b
}
inline func keep(a: u32) -> (r: u32) {
  if a > 3 { r = a } else { r = 3 }
}
func f(c: bool, x: u32) -> u32 {
  let y = pick(c, x, 2)
  let z = keep(y)
  return y + z
}
```

```ents
inline func small(a: u8, b: i16) -> i16 => (a as i16) + b
inline func wrap(a: u8) -> u8 => a * 2
func f(x: u32, y: i32) -> i32 {
  let s = small(x as u8, y as i16)
  let w = wrap(wrap(x as u8))
  return (s as i32) + (w as i32)
}
```

```ents
inline func a(x: u32) -> u32 => b(x) + 1
inline func b(x: u32) -> u32 => c(x) + c(x + 1)
inline func c(x: u32) -> u32 {
  let t = x * 2
  if t > 10 { return 10 }
  return t
}
func f(x: u32) -> u32 => a(x) + a(a(x))
```

```ents
inline func loops(n: u32) -> u32 {
  let t: u32 = 0
  for i in n * 2 {
    for j in i + 1 { t += j }
  }
  let m = min(t * 2, n + t)
  return m
}
func f(n: u32) -> u32 {
  let a: u32 = 0
  for i in n + 1 { a += loops(i) }
  let b = max(loops(a) + 1, loops(n) * 2)
  for k in b + 1 { a += k }
  return a + b
}
```

```ents
inline func bad(x: u32) -> u32 => x + nope
inline func two(x: u32, y: u32) -> u32 => x + y
func f(x: u32) -> u32 => two(x) + two(1.5, x) + x.two()
```

```errors
unknown identifier 'nope'
'two' expected 2 arguments, got 1
argument 1: cannot assign float(1.5) to u32
'two' expected 1 argument after the receiver, got 0
```

```ents
export inline func twice(x: u32) -> u32 => x * 2
inline func half(x: u32) -> u32 {
  assert x % 2 == 0
  return x / 2
}
export func f(x: u32) -> u32 => half(twice(x))
test "inline in a test" {
  let v: u32 = 4
  assert half(v) == 2 && twice(v) == 8
  func local(k: u32) -> u32 => half(k) + v
  assert local(6) == 7
}
```

```ents
inline func nothing() { }
inline func unit(x: u32) { if x > 2 { return } }
inline func stop(x: u32) -> u32 { loop { return x when x > 1 x += 1 } }
func f(x: u32) -> u32 {
  nothing()
  unit(x)
  let r = if x > 5 { stop(x) } else { stop(x + 1) }
  return r
}
```

```ents
inline func first(x: u32) -> u32 {
  defer note(x)
  if x > 3 {
    defer note(1)
    return x when x > 9
  }
  return x + 1
}
global n: u32 = 0
func note(x: u32) { n += x }
func f(x: u32) -> u32 => first(x) + first(x + 1)
```

## Constant casts, exact shifts and the compiler's own locals

A float literal cast with `to` is truncated when the program is compiled, and each of its values has to fit the integer type; `within` saturates. A float constant that has a float type is converted as it is where the program runs. A literal shifted right by a literal is exact, whatever the count: the count is kept in a local of the compiler's own, and those are numbered in the order they are made, a loop's body before its count.

```ents
func a() -> i32 => 1.5 to i32
func b() -> u32 => -1.5 within u32
func c() -> i32 => -(1.5) within i32
func d() -> u8 => 255.9 to u8
func e() -> i64 => 1.0e18 to i64
func f() -> u64 => 1.8e19 to u64
func g() -> i8 => -128.9 to i8
func j() -> u64 => 1.0e30 within u64
func k() -> i64 => -1.0e30 within i64
```

```ents
func a() -> u8 => (-1.0) to u8
func b() -> u8 => -1.5 to u8
func c() -> u8 => 256.0 to u8
func d() -> i32 => 2147483648.0 to i32
func e() -> u64 => 1.9e19 to u64
func f() -> i8 => 127.5 to i8
func g() -> i8 => -129.0 to i8
```

```errors
-1 is out of the range of u8
-1.5 is out of the range of u8
256 is out of the range of u8
2147483648 is out of the range of i32
19000000000000000000 is out of the range of u64
-129 is out of the range of i8
```

```ents
func a() -> i32 => 1.5 as i32
func b() -> u32 => 2.5 as u32
```

```errors
1.5 as i32 on an f64 changes the kind of number: write 1.5 to i32
2.5 as u32 on an f64 changes the kind of number: write 2.5 to u32
```

```ents
func a(p: bool) -> i32 => (if p { 1.5 } else { 2.5 }) to i32
func b(p: bool) -> u8 => (if p { 1.5 } else { 200.5 }) to u8
func d(p: bool) -> u32 => (if p { 1.5 } else { -2.5 }) within u32
```

```ents
func a() -> u32 => (1.5:f32) to u32
func b() -> u8 => (300.5:f64) to u8
func c() -> u8 => (300 to f32) to u8
func d(x: f64) -> u32 => (x + 1.5) to u32
func e() -> u32 => (1.5 + 2.25) to u32
func f() -> i32 => (1.5 * 2.0 - 10.0) within i32
func g() -> u32 => (1.0 / 3.0) to u32
```

```ents
func shifted(p: bool) -> u32 => (if p { 1 } else { 2 }) >> 32
func left(p: bool) -> u32 => (if p { 1 } else { 2 }) << 30
func wide(p: bool) -> i64 => (if p { 1 } else { 2 }) << 40
func neg(p: bool) -> i32 => (if p { -1 } else { -2 }) >> 32
func wide_past(p: bool) -> i64 => (if p { 1 } else { -2 }) >> 70
func byte(p: bool) -> u8 => (if p { 1 } else { 2 }) >> 33
func two(p: bool) -> u32 => ((if p { 4 } else { 8 }) >> 32) + ((if p { 16 } else { 32 }) >> 34)
func more(p: bool, q: bool) -> u32 => (if p { 1 } else { 2 }) >> (if q { 32 } else { 1 })
```

```ents
func f(n: u32) -> u32 {
  do d {
    continue d
  }
  loop l {
    do e {
      continue l when n > 2
      continue e
    }
    break
  }
  return n
}
```

```errors
'd' is a do, which has no head to continue to: break d leaves it, and continue goes to the head of a loop
'e' is a do, which has no head to continue to: break e leaves it, and continue goes to the head of a loop
```

```ents
func u32(x: u64) -> u32 => 7
func f() {
  func bool() {}
  func f64(x: u32) -> u32 => x
}
inline func i8() {}
export func u8() {}
func f32(comptime T: type, x: T) -> T => x
```

```errors
'u32' is a primitive type's name: a function cannot take it
'i8' is a primitive type's name: a function cannot take it
'u8' is a primitive type's name: a function cannot take it
'f32' is a primitive type's name: a function cannot take it
'bool' is a primitive type's name: a function cannot take it
'f64' is a primitive type's name: a function cannot take it
```

```ents
func h() -> u16 => 7.0e4 within u16
func c(p: bool) -> u8 => (if p { 1.5 } else { 300.5 }) to u8
func left(p: bool) -> u32 => (if p { 1 } else { 2 }) << 40
func typed(p: bool) -> u32 => (if p { 1:u32 } else { 2 }) >> 32
func e(p: bool) -> u8 => (if p { 1.5 } else { 300.5 }) within u8
func back(p: bool) -> u32 => ((if p { 1 } else { 2 }) << 40) >> 39
```

```errors
7.0e4 within u16 on an f64 has no wasm instruction: saturate to 32 bits, then to u16's range, min(7.0e4 within u32, 65535) as u16
300.5 is out of the range of u8
cannot assign int(1099511627776|2199023255552) to u32
shift count 32 is not below the width of u32, 32 bits
(if p { 1.5 } else { 300.5 }) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((if p { 1.5 } else { 300.5 }) within u32, 255) as u8
cannot assign int(1099511627776|2199023255552) to u32
```

```ents
func a() -> u8 => (-1.5:f64) to u8
func b() -> u32 => (1.0e10:f64) to u32
func c() -> i32 => (3.0e9:f32) to i32
func d() -> u32 => (3.0e9:f64) to u32
func e() -> i8 => (200.0:f64) to i8
func f() -> u64 => (-1.5:f64) within u64
func g() -> i32 => (2.5:f32 * 2.0) within i32
```

```ents
inline func twice(p: bool) -> u32 => (if p { 1 } else { 2 }) >> 32
func f(p: bool, n: u32) -> u32 {
  let t: u32 = 0
  for i in n + twice(p) { t += i + twice(!p) }
  return t + ((if p { 4 } else { 8 }) >> 40)
}
```

```ents
func f(p: bool, n: u32) -> u32 {
  let t: u32 = 0
  for i in ((if p { 1 } else { 2 }) >> 32) + n { t += ((if p { 4:i64 } else { 8 }) >> 40) to u32 }
  while t < ((if p { 1 } else { 2 }) >> 33) + n { t += ((if p { 4:i64 } else { 8 }) >> 41) to u32 }
  return t
}
```

```ents
inline func one(p: bool) -> u32 => (if p { 1 } else { 2 }) >> 32
inline func two(p: bool) -> i64 => (if p { 1 } else { 2 }) >> 64
func f(p: bool, n: u32) -> u32 {
  let t: u32 = 0
  while t < one(p) + n { t += two(p) as u32 }
  if one(!p) > 2 { t += two(!p) as u32 } elif two(p) > 1 { t += one(p) }
  return t + one(p) * (two(p) as u32)
}
```

```errors
two(p) as u32 on an i64 drops its high 32 bits: write two(p) to u32
two(!p) as u32 on an i64 drops its high 32 bits: write two(!p) to u32
two(p) as u32 on an i64 drops its high 32 bits: write two(p) to u32
```

```ents
inline func one(p: bool) -> u32 => (if p { 1 } else { 2 }) >> 32
func f(p: bool, n: u32) -> u32 {
  let t: u32 = 0
  for i in one(p) + n {
    for j in one(!p) + i { t += one(p) + j }
    let m = min(t * 2, one(!p))
    t += m
  }
  for k in t { for l in k + n { t += l } }
  return t
}
```

## Labels

The name of a `do` or a `loop` is that of none around it in its function, and a `break` or a `continue` names one of its own function's.

```ents
func f(n: u32) -> u32 {
  do d {
    do d { }
    loop d { break }
    loop e { do e { break e } break e }
  }
  loop l {
    do l { break l }
    break l
  }
  return n
}
```

```errors
'd' already names a do or loop around this one: give this one another name
'd' already names a do or loop around this one: give this one another name
'e' already names a do or loop around this one: give this one another name
'l' already names a do or loop around this one: give this one another name
```

```ents
func f(n: u32) -> u32 {
  loop l {
    func g() { break l }
    func h() { continue l }
    func i() { loop l { break l } }
    func j() { do m { break l when n > 1 } }
    func k() { loop { continue l when n > 1 break } }
    break
  }
  do d {
    func a() { continue d }
    func b() { break d }
  }
  return n
}
```

```errors
cannot break out of a nested function
cannot continue out of a nested function
cannot break out of a nested function
cannot continue out of a nested function
cannot continue out of a nested function
cannot break out of a nested function
```

```ents
func f(n: u32) -> u32 {
  do d {
    continue e
    continue d when n > 1
  }
  loop {
    do { continue x }
    break
  }
  func g() { continue }
  func h() { continue q }
  func i() { do { continue } }
  return n
}
test "t" {
  loop l {
    func g() { break l }
    break
  }
  continue
  break
  continue z
  break z
}
```

```errors
'e' names no do block or loop around this continue
'd' is a do, which has no head to continue to: break d leaves it, and continue goes to the head of a loop
'x' names no do block or loop around this continue
cannot continue out of a nested function
'q' names no do block or loop around this continue
cannot continue out of a nested function
cannot break out of a nested function
cannot continue outside a loop
cannot break outside a loop or do
'z' names no do block or loop around this continue
'z' names no do block or loop around this break
```

```ents
func f(n: u32) -> u32 {
  loop a {
    loop b {
      do c {
        continue a when n > 3
        continue b when n > 2
        break c when n > 1
        break a
      }
      n += 1
    }
  }
  return n
}
```

## A call in a constant

The value of a global or a def that calls a function is checked as any call is, and is no constant.

```ents
func one() -> i32 => 1
def k = one()
def m = 1 + one()
def n = one
global g = one
func f() -> i32 => k + m + n
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
'one' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
'one' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func f(a: u32, a: u32) -> u32 => nope
global g: u8 = 300
def k = nope2
func h(b: u8, b: u8) -> u8 => g + k
global x: u32 = h(1, 2)
```

```errors
parameter 'a' is declared twice
cannot assign int(300) to u8
unknown identifier 'nope2'
parameter 'b' is declared twice
global initializer must be a compile-time constant
unknown identifier 'nope'
```

## A guarded return, a value of no register, a branch that leaves

The condition of `return x when c` runs first, and what `x` assigns is assigned where the function returns alone. A variable of type `()` is in no local. What follows a way out of a branch is a statement control does not reach, and never the branch's value.

```ents
func f(c: bool) -> u32 {
  let x: u32
  return (if c { x = 1
    x } else { x = 2
    x }) when c
  return x
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

```ents
func noop() { }
func f() -> u32 {
  let x = noop()
  let y = x
  x
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v = if c { return 1
    2.5:f64 } else { 3:u32 }
  return v
}
```

```ents
global n: u32 = 0
func note(x: u32) { n += x }
func f(c: bool) -> u32 {
  defer note(if c { return 1 } else { 2 })
  return 5
}
```

```errors
cannot return from inside a deferred expression
```

```ents
global live: bool = true
def k = if live { 1 } else { 2 }
def m = 1.0:f32 + 2.0:f32
def p = if true { 1 } else { 2 }
func f() -> u32 => k + p
func g() -> f32 => m
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
```

```ents
memory 1
func f(u32) -> u32 => 0
test "t" { assert f(1) == 0 }
```

```ents
func f(c: bool, n: u32) -> u32 {
  let t: u32 = 0
  while (if c { assert n > 0
    t < n } else { false }) { t += 1 }
  return t
}
test "w" { assert f(true, 3) == 3 }
```

## A deferred expression, and a def's value

Nothing in a deferred call leaves it: no `return`, and no `break` or `continue` of a loop around the `defer`. A def's value is literals and what is computed from them: float arithmetic of a type too, and no `if`, comparison or call.

```ents
global n: u32 = 0
func note(x: u32) { n += x }
func f(c: bool) -> u32 {
  defer note(if c { return 1 } else { 2 })
  return 5
}
```

```errors
cannot return from inside a deferred expression
```

```ents
global n: u32 = 0
func note(x: u32) { n += x }
func f(c: bool) -> u32 {
  loop {
    defer note(if c { break } else { 2 })
    defer note(if c { continue } else { 2 })
    break
  }
  return 5
}
```

```errors
cannot break out of a deferred expression
cannot continue out of a deferred expression
```

```ents
global n: u32 = 0
func note(x: u32) -> u32 { n += x
  return n }
func f(c: bool) -> u32 {
  defer note(if c { return 1 when c
    2 } else { 2 })
  return 5
}
```

```errors
cannot return from inside a deferred expression
```

```ents
func f(c: bool) -> u32 {
  let v = if c { return 1
    2.5:f64 } else { 3:u32 }
  return v
}
```

```ents
global n: u32 = 0
func note(x: u32) { n += x }
func f(c: bool) -> u32 {
  if c { return 1
    note(2)
    2.5:f64 } else { note(3) }
  return 7
}
```

```ents
global n: u32 = 0
func note(x: u32) { n += x }
func f(c: bool) -> u32 {
  loop {
    let v = if c { break
      note(2)
      2:u32 } else { 3:u32 }
    return v
  }
  return 7
}
```

```ents
func noop() { }
func f() -> u32 {
  let x = noop()
  let y = x
  x
  return 1
}
```

```ents
func noop() { }
func g(u: ()) { }
func f() -> u32 {
  let x = noop()
  g(x)
  let z: () = if true { x } else { noop() }
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let x: u32
  return (if c { x = 1
    x } else { x = 2
    x }) when c
  return x
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool) -> u32 {
  let x: u32
  return x when (if c { x = 1
    true } else { x = 2
    c })
  return x
}
```

```ents
func f(u32, b: u32) -> u32 => b
export func g() -> u32 => f(1, 2)
```

```ents
def c = 1 < 2
def d = !true
def e = 7:u32 / 0:u32
def g = 7 % 0
def h = true
def i = h && true
func f() -> bool => c
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
integer '%' by zero: it always traps
def value must be a compile-time constant
```

```ents
global n: u32 = 0
func get() -> u32 { n += 1
  return n }
func note(x: u32) { n += x }
export func f(c: bool) -> u32 {
  let v = if c { return 1
    get() } else { 3:u32 }
  return v
}
export func g(c: bool) -> u32 {
  if c { defer note(7)
    return 1
    get() } else { get() }
  return 2
}
export func h(c: bool) -> u32 {
  let v = if c { return 1
    get() } else { return 2
    get() }
  return 3
}
export func i(c: bool) -> u32 {
  let v = if c { defer get()
    return 1
    get() } else { 3:u32 }
  return v
}
```

```ents
def m = 1.0:f32 + 2.0:f32
def d = 1.5:f64 * 2.0:f64 - 0.25:f64
def q = (0.1:f32 + 0.2:f32) / 3.0:f32
def w = (1.0:f32 + 2.0:f32) to i32
def a = 1.0:f32 / 0.0:f32
def j = (1.0e10:f64 * 1.0:f64) within i32
def t = min(1.0:f32, 2.0:f32)
def r = abs(-1.5:f64)
export func fm() -> f32 => m
export func fd() -> f64 => d
export func fq() -> f32 => q + 1.0
export func fw() -> i32 => w
export func fa() -> f32 => a
export func fj() -> i32 => j
export func ft() -> f32 => t
export func fr() -> f64 => r
```

```ents
global live: bool = true
def k = if live { 1 } else { 2 }
def p = if true { 1 } else { 2 }
def q = 1 + (if true { 1 } else { 2 })
def s = sqrt(2.0:f64)
def u = 1.0:f32 < 2.0:f32
def h = (1.0e10:f64) to i32
def i = (1.0e10:f64 * 1.0:f64) to i32
def e = 1.5:f64 == 1.5:f64 && true
func f() -> u32 => k + p + q
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
```

```ents
global a: i32 = (2.5:f64 + 1.0:f64) to i32
global b: f32 = (1.0:f32 + 2.0:f32) * 2.0
global c: i32 = (1.0e10:f64 * 1.0:f64) to i32
global d: i32 = (1.0e10:f64 * 1.0:f64) within i32
export func f() -> i32 => a + c + d
```

```errors
global initializer must be a compile-time constant
```

```ents
func noop() { }
func g(u: ()) { }
export func f() -> u32 {
  let x = noop()
  g(x)
  let z: () = if true { x } else { noop() }
  let w = z
  return 1
}
```

```ents
global n: u32 = 0
func note(x: u32) { n += x }
export func f(c: bool) -> u32 {
  loop {
    defer note(if c { loop { break }
      1 } else { 2 })
    break
  }
  for i in 3 {
    defer note(if c { 1 } else { continue
      2 })
  }
  return 5
}
```

```errors
cannot continue out of a deferred expression
```

## A literal divisor, a range bound, a variable of no register in a nested function

A divisor of literal type excludes zero, as the number it is in the type the division is computed in, for a compound assignment too. A range bound is at most the values of its type. A bool converted to a float is a constant in a global's value. A nested function captures a variable of type `()` in no register.

```ents
export func f(x: f32) -> f32 => x / 1.0e-60
```

```errors
divisor of '/' may be zero
```

```ents
export func f(x: f32) -> f32 => x / (1.0e-60 + 0.0)
export func g(x: f32) -> f32 {
  let d: f32 = 1.0e-60
  return x / d
}
```

```errors
cannot assign float(1e-60) to f32: not exactly representable
```

```ents
export func f(x: u8#300) -> u8 => x
```

```errors
range bound 300 is too large for u8, which has 256 values
```

```ents
export func f(x: u8#256) -> u8 => x
export func g(x: u8#255) -> u8 => x
export func h(x: u32#4294967296) -> u32 => x
```

```ents
export func h(x: u32#4294967297) -> u32 => x
export func i(x: u16#65537) -> u16 => x
export func j(x: u64#18446744073709551616) -> u64 => x
export func k(x: u64#18446744073709551617) -> u64 => x
```

```errors
range bound 4294967297 is too large for u32, which has 4294967296 values
range bound 65537 is too large for u16, which has 65536 values
range bound 18446744073709551617 is too large for u64, which has 18446744073709551616 values
```

```ents
global g: f32 = true to f32
global h: f64 = false to f64
def d = true to f32
export func f() -> f32 => g + d
export func k() -> f64 => h
```

```ents
func noop() { }
export func f() -> u32 {
  let x = noop()
  let n: u32 = 1
  func inner() -> u32 {
    let y = x
    return n
  }
  return inner()
}
```

```ents
func noop() { }
export func f() -> u32 {
  let x = noop()
  let n: u32 = 1
  func inner() {
    x = noop()
    n = 2
  }
  inner()
  return n
}
```

```ents
export func f(x: f32) -> f32 => x / 0.0
export func g(x: f64) -> f64 => x / 1.0e-400
```

```errors
divisor of '/' may be zero
divisor of '/' may be zero
```

```ents
export func a() -> f64 => 1.0 / 0.0
```

```errors
divisor of '/' may be zero
```

```ents
export func b() -> f32 => 1.0 / 1.0e-60
```

```errors
cannot assign float(1e+60) to f32
```

```ents
export func c(x: f64) -> f64 => x % 0.0
```

```errors
'%' needs integer operands, not f64
```

```ents
export func d(x: f64) -> f64 { x /= 0.0
  return x }
```

```errors
divisor of '/=' may be zero
```

```ents
export func e(p: bool, x: f64) -> f64 => x / (if p { 0.0 } else { 1.0 })
```

```errors
divisor of '/' may be zero
```

```ents
export func f(x: f32) -> f32 { x /= 1.0e-60
  return x }
```

```errors
divisor of '/=' may be zero
```

```ents
export func g(x: f32) -> f32 => x / -0.0
```

```errors
divisor of '/' may be zero
```

```ents
export func h() -> f64 => 1.0 / (2.0 - 2.0)
```

```errors
divisor of '/' may be zero
```

```ents
export func i(x: f32) -> f32 => 1.0e-60 / x
```

```ents
export func j() -> f32 { let v: f32 = 1.0 / 1.0e-60
  return v }
```

```errors
cannot assign float(1e+60) to f32
```

```ents
export func d(x: u32) -> u32 { x /= 0
  return x }
export func e(x: u32) -> u32 { x %= 0
  return x }
export func f(p: bool, x: u32) -> u32 { x /= if p { 0 } else { 1 }
  return x }
```

```errors
integer '/=' by zero: it always traps
integer '%=' by zero: it always traps
divisor of '/=' may be zero
```

```ents
export func f(x: u8#256) -> u8 => x
export func g(x: u64#18446744073709551616) -> u64 => x
```

```ents
export func a() -> u8 {
  let b: u8 = (300 + 0)
  return b }
export func c(x: f32) -> f32 => x * (1.0e-60 + 0.0)
export func d(x: f32) -> f32 => x * ((0.1 + 0.2))
export func e(x: u8) -> u8 => x + (300 + 0)
export func f(x: f32) -> f32 { let y: f32 = (0.1 + 0.2)
  return y }
export func g(x: bool) -> u32 => 1 + (x)
```

```errors
cannot assign int(300) to u8
cannot assign float(1e-60) to f32: not exactly representable
cannot assign float(0.30000000000000004) to f32: not exactly representable
cannot assign int(300) to u8
cannot assign float(0.30000000000000004) to f32: not exactly representable
'+' cannot be applied to bool: cast it to an integer first
```

## A constant sees what is above it, and a literal has a range

The value of a global or a def sees no global declared below it. An arrow body with no value gives back what it wrote. A literal shifted right by a literal is exact for any count that is an `i32`, and an integer literal, written or computed, is in the range of the integer types together. A deferred call may stand in parentheses, and a group of tests has a name.

```ents
export global a: u32 = b + 1
global b: u32 = 3
export func f() -> u32 => a
```

```errors
unknown identifier 'b'
```

```ents
def d = b + 1
global b: u32 = 3
export func f() -> u32 => d
```

```errors
unknown identifier 'b'
```

```ents
global a: u32 = 3
global b: u32 = a + 1
export func f() -> u32 => b
```

```errors
global initializer must be a compile-time constant
```

```ents
export func f() -> u32 {
  let n: u32 = 1
  func bump() { n += 1 }
  func wrapper() => bump()
  wrapper()
  return n
}
test "w" { assert f() == 2 }
```

```ents
export func a() -> i32 => 1 >> 1025
export func b() -> i32 => -1 >> 1025
export func c() -> i32 => 1 >> 5000000000
```

```errors
5000000000 doesn't fit i32
```

```ents
export func a() -> i64 => 1 << 1025
```

```errors
integer literal outside the range -2^63 to 2^512-1
```

```ents
def too_small = -9223372036854775809
def too_big = 18446744073709551616
def fine = 18446744073709551615
def low = -9223372036854775808
```

```errors
integer literal outside the range -2^63 to 2^512-1
```

```ents
export func a() -> i64 => 18446744073709551616 - 18446744073709551615
export func b() -> u64 => 36893488147419103232 / 2
```

```errors
cannot assign int(18446744073709551616) to i64
cannot assign int(18446744073709551615) to i64
cannot assign int(18446744073709551616) to u64
```

```ents
global n: u32 = 0
func note() { n += 1 }
export func f() {
  defer (note())
  defer ((note()))
}
```

```ents
test "" { test "leaf" { assert true } }
```

```errors
a test's name is empty: give it one
```

```ents
test "a" { test "" { assert true } }
test "b" { test "" { test "x" { assert true } } }
```

```errors
a test's name is empty: give it one
a test's name is empty: give it one
```

```ents
def a = 1 << 600
def b = 13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095
def c = 13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095 + 1
def d = 13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084096
def e = 1 >> 5000000000
def f = 1 << 5000000000
def g = 0 << 2000
def h = -9223372036854775808 - 1
def i = -(9223372036854775809)
def j = ~9223372036854775808
def k = abs(-9223372036854775808) * -2
def l = 1 >> 1025
def m = (1 << 511) * 2
def n = min(-9223372036854775809, 1)
def o = 7 >> -1
def p = 1 << 1024
```

```errors
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
5000000000 doesn't fit i32
5000000000 doesn't fit i32
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
integer literal outside the range -2^63 to 2^512-1
shift count -1 is negative
integer literal outside the range -2^63 to 2^512-1
```

A literal that an argument is given says which argument it is, also where a shift is exact.

```ents
def shifted = 600 >> 1
def added = 300 + 1
func small(x: u8) -> u8 => x
func f() -> u8 => small(shifted)
func g() -> u8 => small(added)
```

```errors
argument 1: cannot assign int(300) to u8
argument 1: cannot assign int(301) to u8
```

```ents
global n: u32 = 0
func note() { n += 1 }
func quiet() => note()
func pick(c: bool) => if c { note() }
export func f(c: bool) -> u32 {
  let k: u32 = 1
  func inner() => if c { k += 1 }
  func other() => quiet()
  inner()
  other()
  pick(c)
  return k + n
}
test "w" { assert f(true) == 4 }
```

```ents
export global a: u32 = a + 1
def d = d + 1
test "t" {
  def e = a + 1
  assert e == 2
}
```

```errors
unknown identifier 'a'
unknown identifier 'd' — did you mean 'a'?
def value must be a compile-time constant
```

## What a body declares

A function in a body has a name and no comptime parameter, and a generic type is declared at module level. A function of the module has a name.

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
a function declared in a function body needs a name: func name(x: T) -> R => ...
a generic function is declared at module level, not inside a function
a generic type is declared at module level, not inside a function
cannot break out of a nested function
a nested function cannot declare a function: declare 'inner' before 'outer', in the function around it
```

```ents
func(x: u32) -> u32 => x + 1
export func(x: u32) -> u32 => x + 2
func f() -> u32 => 1
```

```errors
a function needs a name: func name(x: T) -> R => ...
a function needs a name: func name(x: T) -> R => ...
```

## Operands that are no bool, and bools that are operands

Each operand of `&&` and `||` is a bool, and each that is none is said. An operator says what it does not take of its left operand before its right, and a compound assignment of its variable first. A refused comparison is a bool all the same.

```ents
func f() { let v = true | 1 }
```

```errors
mismatched operands for '|': bool and int(1) (cast one side explicitly)
```

```ents
func f() { let v = 1 | true }
```

```errors
mismatched operands for '|': bool and int(1) (cast one side explicitly)
```

```ents
func f() { let v = true + true }
```

```errors
'+' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: i32) { let v = true + a }
```

```errors
'+' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: i32) { let v = true & a }
```

```errors
mismatched operands for '&': bool and i32 (cast one side explicitly)
```

```ents
func f(a: i32) { let v = true < a }
```

```errors
'<' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: i32) { let v = true == 1 }
```

```errors
mismatched operands for '==': bool and int(1) (cast one side explicitly)
```

```ents
func f(a: i32) { let v = true < false }
```

```errors
'<' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: f32) { let v = true ^ 1.5 }
```

```errors
'^' needs integer operands, not float(1.5)
```

```ents
func f(a: bool) { let v = a % a }
```

```errors
'%' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: bool) { let v = a << 1 }
```

```errors
'<<' cannot be applied to bool: cast it to an integer first
```

```ents
func f() { while 1 && 7:u64 { } }
```

```errors
operand of '&&' must be bool, not int(1)
operand of '&&' must be bool, not u64
```

```ents
func f(a: i32, b: f32) -> bool => a || b
```

```errors
operand of '||' must be bool, not i32
operand of '||' must be bool, not f32
```

```ents
func f(a: i32, b: bool) -> bool => b && a
```

```errors
operand of '&&' must be bool, not i32
```

```ents
func f(g: bool) {
  let v: i64
  if g || v { }
}
```

```errors
operand of '||' must be bool, not i64
'v' may be unassigned here: assign it on every path before reading it
```

```ents
func f(g: bool) {
  let v: i64
  let w = v + 1.5
  let x: bool = 1
}
```

```errors
float literal 1.5 meets i64: write v to f64
cannot assign int(1) to bool
'v' may be unassigned here: assign it on every path before reading it
```

```ents
func f(a: f32) { a ^= ~a }
```

```errors
'^' needs integer operands, not f32
'~' needs an integer, not f32
```

```ents
func f(a: f32) { a ^= 1 }
```

```errors
'^' needs integer operands, not f32
```

```ents
func f(a: f32) { a ^= (9:u32) as u8 >> 3 }
```

```errors
'^' needs integer operands, not f32
```

```ents
func f(a: f32, b: i32) { a %= b }
```

```errors
'%' needs integer operands, not f32
```

```ents
func f(a: f64) { a &= 1.5 }
```

```errors
'&' needs integer operands, not f64
```

```ents
func f(a: f64) { a <<= 1 }
```

```errors
'<<' needs integer operands, not f64
```

```ents
func f(a: i32) { a <<= 1.5 }
```

```errors
'<<=' needs an integer count, not float(1.5)
```

```ents
func f(a: bool) { a += 1 }
```

```errors
'+' cannot be applied to bool: cast it to an integer first
```

```ents
func f(a: f64) { let v = (a + 1.0) within u8 }
```

```errors
(a + 1.0) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((a + 1.0) within u32, 255) as u8
```

```ents
func f(a: f64) { let v = a within u8 }
```

```errors
a within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min(a within u32, 255) as u8
```

```ents
func f(a: f64) { let v = (a) within u8 }
```

```errors
(a) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((a) within u32, 255) as u8
```

```ents
func f(a: f64) { let v = sqrt(a) within i8 }
```

```errors
sqrt(a) within i8 on an f64 has no wasm instruction: saturate to 32 bits, then to i8's range, max(min(sqrt(a) within i32, 127), -128) as i8
```

```ents
func f(a: f64) { let v = 1.5 within i16 }
```

```errors
1.5 within i16 on an f64 has no wasm instruction: saturate to 32 bits, then to i16's range, max(min(1.5 within i32, 32767), -32768) as i16
```

```ents
func f(a: f64) { let v = -a within i16 }
```

```errors
a within i16 on an f64 has no wasm instruction: saturate to 32 bits, then to i16's range, max(min(a within i32, 32767), -32768) as i16
```

## A refused test is a bool

A comparison, `&&` and `||` give a bool whatever is wrong with their operands: a place that takes none refuses it too. A name that is not known, a function's name and a value of another type are the same there.

```ents
func g(x: u32) -> u32 => x

func unknown(x: u32) -> i16 => nope == x
func both(x: u32) -> i16 => nope == g
func function(x: u32) -> i16 => x == g
func functions() -> i16 => g >= g
func behind(x: u32) -> i16 => g == nope
func types(x: u32, y: i32) -> i16 => x == y
func one(x: u32) -> i16 => nope && x == 1
func other(x: u32) -> bool => nope == x
```

```errors
unknown identifier 'nope'
cannot assign bool to i16
unknown identifier 'nope'
cannot assign bool to i16
'==' cannot be applied to u32 and func(x: u32) -> u32: 'g' is a function, which has no run-time value yet
cannot assign bool to i16
'>=' cannot be applied to func(x: u32) -> u32 and func(x: u32) -> u32: 'g' is a function, which has no run-time value yet
cannot assign bool to i16
unknown identifier 'nope'
cannot assign bool to i16
mismatched operands for '==': i32 and u32
cannot assign bool to i16
unknown identifier 'nope'
cannot assign bool to i16
unknown identifier 'nope'
```

The address of one is asked for as that of any value that has none.

```ents
func a(x: u8) -> *u8 => &(nope && true)
func b(x: u8) -> *u8 => &(x == nope)
```

```errors
unknown identifier 'nope'
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
unknown identifier 'nope'
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

## Constant bools, and an `if` that is a statement

Two constant bools under `&`, `|` and `^` are one constant. An `if` in parentheses that is a statement is the statement: its branches give no value.

```ents
func f() -> bool => true ^ true
```

```ents
func f() -> bool => true & false
```

```ents
func f() -> bool => false | false
```

```ents
func f() -> bool => true == false
```

```ents
func f() -> bool => true != false
```

```ents
func f() -> bool => !true
```

```ents
func f() -> bool => !(true ^ false)
```

```ents
func f() -> bool => !true ^ false
```

```ents
func f() -> bool => true && false
```

```ents
func f() -> bool => 1 < 2
```

```ents
func f() -> bool => 1:u8 < 2:u8
```

```ents
func f() -> bool => (true ^ true) == (1 < 2)
```

```ents
func f() -> bool => (true && true) ^ true
```

```ents
func f(a: bool) -> bool => a ^ (true ^ true)
```

```ents
func f() -> i32 => (true ^ true) to i32
```

```ents
func f() -> i32 => true to i32
```

```ents
func f() -> u8 => (false | true) as u8
```

```ents
def k = true ^ false
func f() -> bool => k
```

```ents
global g = true ^ false
func f() -> bool => g
```

```ents
global g = !true
func f() -> bool => g
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = 1 < 2
func f() -> bool => g
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = true && false
func f() -> bool => g
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = true == false
func f() -> bool => g
```

```errors
global initializer must be a compile-time constant
```

```ents
func f() -> i32 {
  (if true { 1 } else { 7 })
  return 1
}
```

```ents
func f() -> i32 {
  (if true { 1:u32 } else { 4294967295 })
  return 1
}
```

```errors
4294967295 doesn't fit i32
```

```ents
func f(a: i32, b: f32) -> i32 {
  (if true { a } else { b })
  return 1
}
```

```ents
func g() -> i32 => 1
func f(a: i32, b: f32) -> i32 {
  (if true { g() } else { g() + 1 })
  return 1
}
```

```ents
func f(a: i32, b: f32) -> i32 {
  ((if true { a } else { b }))
  return 1
}
```

```ents
func f(a: i32) -> i32 {
  (if true { a } else { 2 }) + 1
  return 1
}
```

```ents
func f(a: i32) -> i32 {
  1 + 2
  (a)
  a + 1
  return 1
}
```

```ents
func f(a: i32) -> i32 {
  defer abs(if a > 1 { 1 } else { 2 })
  return 1
}
```

```ents
func f(a: i32) {
  (if a > 1 { 1 } else { 2.5 })
}
```

## A second declaration of a name, and a variable with no value

The body of a second function of a name and the value of a second def are checked as the first are. What is wrong with an exported declaration is said where the declaration is. A variable read with no value is said after what else is wrong in its body, and once.

```ents
export func e() -> u32 { }
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
export "x" func e() -> u32 { }
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
global g: bool = true
export global g: bool = true
```

```errors
'g' is already declared
```

```ents
func f() -> f64 => 1.0
export "xf" func f() -> f64 => 1
```

```errors
'f' is already declared (first declared at 1:6)
integer literal at f64: write 1.0
```

```ents
func f() -> f64 => 1.0
func f() -> f64 => 1
```

```errors
'f' is already declared (first declared at 1:6)
integer literal at f64: write 1.0
```

```ents
func f(a: i32) -> i32 => a
func f(a: i32) -> i32 { let v: bool = a }
func g() -> i32 => f(1)
```

```errors
'f' is already declared (first declared at 1:6)
cannot assign i32 to bool
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
global g: bool = true
global g: bool = 1
func f() -> bool => g
```

```errors
'g' is already declared
```

```ents
def g = 1
def g = 1.5 + 1
func f() -> i32 => g
```

```errors
'g' is already declared
integer and float literals do not mix: write 1.0
```

```ents
export func e() -> u32 => 1
export "e" func e2() -> u32 => 1
```

```errors
export name 'e' is used twice: give one an explicit name, as in export "e_2" func e2(...)
```

```ents
export "test:x" func e() -> u32 => 1
```

```errors
export name 'test:x' begins with 'test:', which the test build gives its tests: give it another name
```

```ents
export func u8() -> u32 => 1
```

```errors
'u8' is a primitive type's name: a function cannot take it
```

```ents
export global g: u32 = 1.5
```

```errors
cannot assign float(1.5) to u32
```

```ents
func f() -> u32 => 1
export global g: u32 = f()
```

```errors
global initializer must be a compile-time constant
```

```ents
export inline func e(a: i32) -> i32 { }
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
test "t" {
  let v: i64
  let w = v + 1.5
  let x: bool = 1
}
```

```errors
float literal 1.5 meets i64: write v to f64
cannot assign int(1) to bool
'v' may be unassigned here: assign it on every path before reading it
```

```ents
func f() -> i32 {
  let v: i64
  func n() -> i64 {
    let w: i64
    let z: bool = 1
    return w + v
  }
  let x: bool = 1
  return 1
}
```

```errors
cannot assign int(1) to bool
'w' may be unassigned here: assign it on every path before reading it
cannot assign int(1) to bool
'v' may be unassigned here: a nested function captures it where the function is declared, so assign it before that
```

```ents
func f() -> (r: i32) {
  let v: i64
  let x: bool = 1
  return when v > 1
  let y: bool = 2
}
```

```errors
cannot assign int(1) to bool
cannot assign int(2) to bool
'v' may be unassigned here: assign it on every path before reading it
'r' may be unassigned here: assign it on every path before returning
```

```ents
func g(a: i64) { }
func f() {
  let v: i64
  defer g(v)
  let x: bool = 1
}
```

```errors
cannot assign int(1) to bool
'v' may be unassigned here: assign it on every path before reading it
```

```ents
func f(a: bool) -> i64 => if a { 1.5 } else { 1 }
```

```errors
integer and float literals do not mix: write 1.0
```

```ents
global g: i32 = h
global h: i32 = 1
```

```errors
unknown identifier 'h'
```

```ents
global g1: u32 = g9
func f4() -> i8 => 1
```

```errors
unknown identifier 'g9'
```

```ents
global g1: u32 = 1
global g2: u32 = g3
func f4() -> i8 => 1
```

```errors
unknown identifier 'g3' — did you mean 'g1'?
```

```ents
def k1 = 1
def k2 = k3
func f4() -> i8 => 1
```

```errors
unknown identifier 'k3' — did you mean 'k1'?
```

```ents
def k1 = 1
def k2 = f5
func f4() -> i8 => 1
```

```errors
unknown identifier 'f5' — did you mean 'k1'?
```

```ents
global g1: u32 = 1
func f4() -> u32 => g2
```

```errors
unknown identifier 'g2' — did you mean 'g1'?
```

```ents
func f4() -> u32 => f5()
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
```

```ents
func f4() -> u32 => 1
global g1: u32 = f5()
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
```

```ents
func f4() -> u32 => 1
global g1: u32 = f4
```

```errors
'f4' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

## The name an unknown one is like

A constant is offered no function declared below it.

```ents
func f4() -> u32 => 1
global g1: u32 = f5()
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
```

```ents
func f4() -> u32 => 1
global g1: u32 = f5
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
```

```ents
func f4() -> u32 => 1
def k1 = f5
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
```

```ents
global g1: u32 = 1
def k1 = g2
```

```errors
unknown identifier 'g2' — did you mean 'g1'?
```

```ents
def k1 = 1
global g1: u32 = k2
```

```errors
unknown identifier 'k2' — did you mean 'k1'?
```

```ents
global g2: u32 = 1
global g1: u32 = g3
```

```errors
unknown identifier 'g3' — did you mean 'g2'?
```

```ents
global g1: u32 = g3
global g2: u32 = 1
```

```errors
unknown identifier 'g3'
```

```ents
def k1 = k3
def k2 = 1
```

```errors
unknown identifier 'k3'
```

```ents
test "t" {
  def k1 = f5
  func f4() { }
}
```

```errors
unknown identifier 'f5'
```

```ents
func f4() -> u32 => 1
global g1: u32 = f5(1) + 1
func f6() -> u32 => g2
```

```errors
unknown identifier 'f5' — did you mean 'f4'?
unknown identifier 'g2' — did you mean 'g1'?
```

## Builtins of constants

`min`, `max`, `abs` and `copysign` of constants are one constant, also where a float is computed among them or a bool is converted.

```ents
func f() -> f64 => sqrt(4.0:f64 + 5.0)
```

```ents
func f() -> f64 => sqrt(4.0)
```

```ents
func f() -> f32 => ceil(1.5:f32 * 1.5)
```

```ents
func f() -> f32 => floor(1.5:f32 * 1.5)
```

```ents
func f() -> f64 => trunc(1.5:f64 * 1.5)
```

```ents
func f() -> f64 => nearest(1.5:f64 * 1.5)
```

```ents
func f() -> f64 => nearest(2.5)
```

```ents
func f() -> i32 => abs(3:i32 - 5)
```

```ents
func f() -> i32 => abs(-5:i32)
```

```ents
func f() -> i32 => min(3:i32 * 2, 5)
```

```ents
func f(a: i32) -> i32 => max(3:i32 * 2, a)
```

```ents
func f() -> u8 => clz(1:u32 + 2)
```

```ents
func f() -> u8 => clz(8)
```

```ents
func f() -> u8 => ctz(8:u64)
```

```ents
func f() -> u8 => popcnt(255:u16)
```

```ents
func f() -> u64 => mul_hi(4:u64, 5:u64 + 1)
```

```ents
def k = 2.5:f32 * 2.0
func f() -> f32 => min(k, 1.0)
```

```ents
global g = min(2.5:f32 * 2.0, 1.0)
func f() -> f32 => g
```

```ents
func f() -> f32 => 2.5:f32 * 2.0 + 1.0
```

```ents
func f() -> f32 => -(2.5:f32 * 2.0)
```

```ents
func f() -> f64 => (2.5:f32 * 2.0) to f64
```

```ents
func f() -> i32 => (2.5:f32 * 2.0) to i32
```

```ents
func f() -> f32 => abs(-(2.5:f32))
```

```ents
func f() -> f32 => copysign(abs(2.5:f32 - 3.0), min(1.0, 2.0))
```

```ents
global g: u8 = true as u8
func f() -> u8 => g
```

```ents
global g: u8 = (true as u8) + 1
func f() -> u8 => g
```

```ents
func f() -> f64 => (true to f64) + 1.0
```

```ents
global g: f64 = true to f64
func f() -> f64 => g
```

```ents
func f() -> u8 => min(true as u8, 1)
```

## What a constant is

The value of a global or a def is a constant where it is computed from constants by operators, casts and those builtins. A value refused where it is has its error, and is said to be no constant only where a cast or a comparison still gives it a type.

```ents
global g = sqrt(4.0:f64)
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = ceil(4.5:f64)
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = abs(-4.5:f64)
```

```ents
global g = abs(-4:i32 + 1)
```

```ents
global g = min(4:i32 + 1, 3)
```

```ents
global g = copysign(4.5:f64, -1.0)
```

```ents
global g = clz(4:u32)
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = popcnt(4:u32 + 1)
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = mul_hi(4:u64, 5:u64)
```

```errors
global initializer must be a compile-time constant
```

```ents
global g: u8 = true as u8
```

```ents
global g: u8 = (true as u8) + 1
```

```ents
global g: f64 = true to f64
```

```ents
global g = -(4.5:f64 + 1.0)
```

```ents
global g = ~(4:i32 + 1)
```

```ents
global g = 4:i32 == 4
```

```errors
global initializer must be a compile-time constant
```

```ents
global g = nearest(4.5:f32)
```

```errors
global initializer must be a compile-time constant
```

```ents
def k = sqrt(4.0:f64)
func f() -> f64 => k
```

```errors
def value must be a compile-time constant
```

```ents
def k = abs(-4.5:f64 + 1.0)
func f() -> f64 => k
```

```ents
def k = clz(4:u32)
func f() -> u8 => k
```

```errors
def value must be a compile-time constant
```

```ents
def k = true to i32
func f() -> i32 => k
```

```ents
def k = 2.5:f32 * 2.0 + 1.0
func f() -> f32 => k * k
```

```ents
def k = (2:i32 + 3) * 2
func f() -> i32 => k * k
```

```ents
def k = 2.5 * 2.0 + 1.0
func f() -> f32 => k * k
```

```ents
def k = -(2.5:f32 * 2.0)
func f() -> f32 => k
```

```ents
def k = (2:u8 + 1) as u32
func f() -> u32 => k
```

```ents
def k = (2.5:f32 * 0.1) to f64
func f() -> f64 => k
```

A def that reads the length of an array written out is the number, and is folded with the constants it stands among.

```ents
def n = [5, 6].len
def m = n + 1
func f() -> u32 => 1 + n
func g() -> u32 => 1 + m
func h(x: u32) -> u32 => x % n
func i(x: u32) -> u32 => max((60 >> 2, 0).0, 1)
```

## Float constants under an operator

A float operator on constants is computed where the program is compiled, and a bool converted to a float is a number there.

```ents
func f() -> f32 => min(1.0, 3.0) + -7.75:f32
```

```ents
func f() -> f32 => 1.0 + -7.75:f32
```

```ents
def k = 1.0 + -7.75:f32
func f() -> bool => k > k
```

```ents
def k = 1.0 + -7.75:f32
func f() -> f32 => k
```

```ents
def k = 1.0 + -7.75:f32
func f() -> f32 => k + 1.0
```

```ents
def k = 1.0 + -7.75:f32
func f(a: f32) -> f32 => k + a
```

```ents
def k = 1.0 + -7.75:f32
func f(a: f32) -> bool => k > a
```

```ents
func f(a: f32) -> bool => 1.0 + -7.75:f32 > a
```

```ents
func f() -> bool => 1.0 + -7.75:f32 > 2.0 + 1.0:f32
```

```ents
func f() -> bool => 1:i32 + 2 > 2:i32 + 1
```

```ents
def k = 2.5:f32 * 2.0 + 1.0
func f() -> bool => k > k
```

```ents
func f() -> f32 => min(2.0:f32, 3.0) + 1.0
```

```ents
func f() -> f32 => abs(2.0:f32) * 3.0
```

```ents
func f() -> f32 => abs(2.0:f32 - 3.0) * 3.0
```

```ents
func f() -> f32 => min(2.0:f32 + 1.0, 3.0)
```

```ents
func f() -> f32 => min(2.0, 3.0:f32 + 1.0)
```

```ents
func f() -> f32 => max(abs(2.0:f32 - 3.0), 0.5)
```

```ents
func f() -> i32 => max(abs(2:i32 - 3), 5 + 1:i32)
```

```ents
func f() -> f64 => copysign(2.0:f64 * 3.0, -1.0) + 1.0
```

```ents
def k = true as u8
func f() -> u8 => k
```

```ents
func f() -> u8 => max(true as u8, 0)
```

```ents
func f() -> f64 => abs(true to f64)
```

## A def that calls a builtin

A def whose value names nothing is its value where it is named. One that calls a builtin is the number it comes to.

```ents
def k3 = min(1.0, 3.0) + -7.75:f32
func f() -> bool => k3 > k3
```

```ents
func f() -> bool => min(1.0, 3.0) + -7.75:f32 > min(1.0, 3.0) + -7.75:f32
```

```ents
def k3 = min(1.0, 3.0) + -7.75:f32
func f() -> f32 => k3
```

```ents
func f() -> f32 => min(1.0, 3.0) + -7.75:f32
```

```ents
func f() -> bool => min(1.0, 3.0) + -7.75:f32 > 1.0
```

```ents
func f(a: f32) -> bool => min(1.0, 3.0) + -7.75:f32 > a
```

```ents
func f(a: f32) -> f32 => min(1.0, 3.0) + a
```

```ents
func f(a: f32) -> f32 => (min(1.0, 3.0) + -7.75:f32) * a
```

```ents
func f(a: f32) -> f32 => (1.0 + -7.75:f32) * a
```

```ents
func f(a: f32) -> f32 => (abs(1.0) + -7.75:f32) * a
```

```ents
func f(a: f32) -> f32 => (abs(1.0:f32) + -7.75:f32) * a
```

```ents
func f(a: f32) -> f32 => (min(1.0, 3.0) * 2.0 + -7.75:f32) * a
```

```ents
func f(a: f32) -> f32 => (-7.75:f32 + min(1.0, 3.0)) * a
```

```ents
func f(a: i32) -> i32 => (min(1, 3) + -7:i32) * a
```

## An `if` among the branches of an `if`, narrow division, `~`

The type the branches agree on is the type of each value an inner `if` gives. A narrow signed quotient is brought into its range where it is computed, and the complement of a signed value in range is in range.

```ents
func f(c: bool, a: u8, b: u8) -> i64 => if c { a } else { b }
```

```ents
func f(c: bool, a: u8, b: u8) -> i64 {
  let x: i64 = if c { a } else { b }
  return x
}
```

```ents
func f(c: bool, a: u8, b: u8, x: i64) -> i64 => x + if c { a } else { b }
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 => if c { b } else { if c { a } else { 2:u8 } }
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 => if c { b } else { if c { 0 } else { 2:u8 } }
```

```ents
func f(c: bool, a: u8, b: u16) -> i64 => if c { b } else { if c { a } else { 2:u8 } }
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 {
  let v = if c { b } else { if c { a } else { 2:u8 } }
  return v
}
```

```ents
func g(x: i64) -> i64 => x
func f(c: bool, a: u8, b: i64) -> i64 => g(if c { a } else { if c { a } else { 2:u8 } })
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 => if c { b } else { min(if c { a } else { 2:u8 }, 3) }
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 => if c { b } else { (if c { a } else { 2:u8 }) }
```

```ents
func f(c: bool, a: u8, b: i64) -> i64 => if c { b } else {
  let k = a
  if c { k } else { 2:u8 }
}
```

```ents
func f(a: i8, b: i8) -> i8 => a / b * b
```

```ents
func f(a: i8, b: i8) -> bool => a / b < b
```

```ents
func f(a: i8, b: i8) -> i8 {
  let v: i8 = a / b
  return v
}
```

```ents
func f(a: u8, b: u8) -> u8 => a / b * b
```

```ents
func f(a: i16) -> i32 => min(1, ~a)
```

```ents
func f(a: u16) -> u32 => min(1, ~a)
```

```ents
func f(a: i8) -> i8 => ~(a + a)
```

```ents
func f(a: i16) -> i32 => min(1, -a)
```

## A `let` with no type, a `break` that is refused, the order in a test

A variable whose `let` wrote no type and gave it a constant is named where it meets another type, with the `let` to write. A refused `break` ends its path all the same. What is wrong in a test is said in the order it is checked: a nested function where it is declared.

```ents
func f(a: u32) -> u32 {
  let v = 1
  return v & a
}
```

```errors
mismatched operands for '&': i32 and u32 ('v' is an i32, as its let writes no type: write let v: u32 = 1)
```

```ents
func f(a: u32) -> u32 {
  let v = 1
  return a + v
}
```

```errors
mismatched operands for '+': i32 and u32 ('v' is an i32, as its let writes no type: write let v: u32 = 1)
```

```ents
func f(a: u32) -> u32 {
  let v = -1
  return a + v
}
```

```errors
mismatched operands for '+': i32 and u32 (write a cast, as in x as T)
```

```ents
func f(a: u32, b: i32) -> u32 {
  let v = b
  return a + v
}
```

```errors
mismatched operands for '+': i32 and u32 (write a cast, as in x as T)
```

```ents
func f(a: f32) -> f32 {
  let v = 1.5
  return a + v
}
```

```errors
cannot assign f64 to f32: 'v' is an f64, as its let writes no type: write let v: f32 = 1.5
```

```ents
func f(a: f32) -> f32 {
  let v = 0.1
  return a + v
}
```

```errors
cannot assign f64 to f32: 'v' is an f64, as its let writes no type: write let v: f32 = 0.1
```

```ents
func f(a: u32) -> u32 {
  let v = 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1
  return v & a
}
```

```errors
mismatched operands for '&': i32 and u32 ('v' is an i32, as its let writes no type: write let v: u32 = ...)
```

```ents
func f(a: u32) -> bool {
  let v = 1
  return v < a
}
```

```errors
mismatched operands for '<': i32 and u32 ('v' is an i32, as its let writes no type: write let v: u32 = 1)
```

```ents
func f() -> i32 {
  defer abs(if 1 { break } else { 2 })
  return 1
}
```

```errors
condition must be bool, not int(1)
cannot break outside a loop or do
```

```ents
test "t" {
  func n() {
    defer abs(if true { break } else { })
  }
}
```

```errors
cannot break out of a nested function
abs requires a numeric type, got ()
```

```ents
test "t" {
  let v: i64
  func n(a: i32) -> i32 {
    let w: bool = 1
    return a
  }
  let x = v + n(1.5)
  let y: bool = 2
}
```

```errors
cannot assign int(1) to bool
argument 1: cannot assign float(1.5) to i32
cannot assign int(2) to bool
'v' may be unassigned here: assign it on every path before reading it
```

## A declaration's errors in its turn

What is wrong with a declaration is said in the order the declarations are written: a signature's names, then its types, then that its name is taken. The names of the exports come after them. A constant sees no function declared below it. A result with the name of a parameter is no variable.

```ents
def mask = ~0:u64 << 8
func over() -> u8 => 1
func over() -> u32 => x
```

```errors
4722366482869645213440 does not fit u64: a constant does not wrap. To drop the bits past it, write 0xffffffffffffff00:u64
'over' is already declared (first declared at 2:6)
unknown identifier 'x'
```

```ents
func f() -> u64 => a
func f(b: u64, b: i32) -> u64 => a
```

```errors
parameter 'b' is declared twice
'f' is already declared (first declared at 1:6)
unknown identifier 'a' — did you mean 'f'?
unknown identifier 'a' — did you mean 'b'?
```

```ents
global spare
global spare: u32
```

```errors
a global needs a type or a value
'spare' is already declared
```

```ents
global count: bool = 0
global count: u64 = 0
```

```errors
cannot assign int(0) to bool
'count' is already declared
```

```ents
func i8() -> u32 => 1
 func i8() {}
```

```errors
'i8' is a primitive type's name: a function cannot take it
'i8' is already declared (first declared at 1:6)
```

```ents
func f(a: i32) -> i32 => 1
def a = 1
func f() -> f32 => a
```

```errors
'a' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
'f' is already declared (first declared at 1:6)
integer literal at f32: write 1.0
```

```ents
def c = 1
func narrow(c: u8) -> u8 => x
func c() -> u8 => 1
```

```errors
'c' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'c' is already declared
unknown identifier 'x' — did you mean 'c'?
```

A comptime function parameter is one also where its type has a name.

```ents
def less = 3
type Cmp = (u32, u32) -> bool
func pick(comptime less: Cmp, a: u32) -> u32 => a
```

```errors
'less' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = 1
func h(b: u8, b: u8) -> u8 => g
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
parameter 'b' is declared twice
unknown identifier 'g' — did you mean 'b'?
```

```ents
def d = 2
func f(d: f64) -> (d: u32) { }
```

```errors
'd' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
result 'd' is already a parameter
'd' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
```

```ents
export func f() -> u32 => 1
export "f" func g() -> u32 => 1
global g1: u8 = 300
```

```errors
cannot assign int(300) to u8
export name 'f' is used twice: give one an explicit name, as in export "f_2" func g(...)
```

```ents
export "test:a" func g() -> u32 => 1
global g1: u8 = 300
func g() {}
```

```errors
cannot assign int(300) to u8
'g' is already declared (first declared at 1:22)
export name 'test:a' begins with 'test:', which the test build gives its tests: give it another name
```

```ents
memory 1
global a: u8 = 300
memory 2
global b: u8 = 300
```

```errors
cannot assign int(300) to u8
memory is already declared: a program has one memory declaration at most (first declared at 1:1)
cannot assign int(300) to u8
```

```ents
global g: i32 = f()
func f() -> i32 => 1
```

```errors
unknown identifier 'f'
```

```ents
func f() -> u32 {
  func k(k: u32) -> (k: u32) { }
}
```

```errors
result 'k' is already a parameter
'k' is already declared: a parameter of a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
'k' is already declared: a result of a nested function cannot reuse the name of a nested function in scope (first declared at 2:8)
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
def d = 1
func f() -> u32 {
  func k(d: u32, d: u32) -> (d: u32) { return }
  return 1
}
```

```errors
'd' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
parameter 'd' is declared twice
result 'd' is already a parameter
'd' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
```

```ents
def d = 1
test "t" {
  func k(d: u32) -> (d: u32) { return }
}
```

```errors
'd' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
result 'd' is already a parameter
'd' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
```

```ents
func (a: u32, a: u32) -> u32 => 1
global a: u8 = 300
```

```errors
a function needs a name: func name(x: T) -> R => ...
cannot assign int(300) to u8
```

```ents
def d = 1
func f() -> (d: u32) { }
```

```errors
'd' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
'd' may be unassigned here: assign it on every path before returning
```

```ents
func f(n: u32) -> (n: u32) {
  while n { }
}
```

```errors
result 'n' is already a parameter
condition must be bool, not u32
```

```ents
func f() -> i32 => 1
global g: i32 = f()
```

```errors
global initializer must be a compile-time constant
```

```ents
def k = f() + 1
func f() -> i32 => 1
```

```errors
unknown identifier 'f'
```

```ents
def k = fa() + 1
func f() -> i32 => 1
func fb() -> i32 => 1
```

```errors
unknown identifier 'fa'
```

```ents
global g: i32 = f
func f() -> i32 => 1
```

```errors
unknown identifier 'f'
```

```ents
test "t" {
  def k = f()
  assert k == 1
}
func f() -> i32 => 1
```

```errors
def value must be a compile-time constant
```

```ents
def k1 = 4:u64 + 18446744073709551617
```

```errors
cannot assign int(18446744073709551617) to u64
```

```ents
global g2: u16 = 1:u16 * -300
```

```errors
cannot assign int(-300) to u16
```

```ents
global g2: u16 = (1:u16 * -300) + 1:u16
```

```errors
cannot assign int(-300) to u16
```

```ents
global g2: u8 = -1 - 1:u8
```

```errors
cannot assign int(-1) to u8
```

```ents
global g2: i32 = (1.5 % 2) to i32
```

```errors
'%' needs integer operands, not float(1.5)
global initializer must be a compile-time constant
```

```ents
global a: u16 = 1
global g2: u16 = a * -300
```

```errors
cannot assign int(-300) to u16
global initializer must be a compile-time constant
```

```ents
global g2: bool = 1.5 < 1:u8
```

```errors
float literal 1.5 meets u8: write (1:u8) to f64
global initializer must be a compile-time constant
```

## An integer where a float is

A float that meets an integer says so at the integer, whichever side it is on, and between the branches of an `if` as between operands.

```ents
func f(a: u8) -> f64 => 1.5 + a
```

```errors
float literal 1.5 meets u8: write a to f64
```

```ents
func f(a: u8) -> f64 => 1.5 + (a)
```

```errors
float literal 1.5 meets u8: write (a) to f64
```

```ents
func f(a: u8, b: f32) -> f32 => b + a
```

```errors
an integer never becomes a float implicitly: write a to f32
```

```ents
func f(a: u8, b: f32) -> bool => b < a
```

```errors
an integer never becomes a float implicitly: write a to f32
```

```ents
func f(a: u8) -> bool => 1.5 < a
```

```errors
float literal 1.5 meets u8: write a to f64
```

```ents
func f(a: u8) -> f64 => (a) + 1.5
```

```errors
float literal 1.5 meets u8: write (a) to f64
```

```ents
func f(a: u8) -> f64 => 1.5 + (2.5 * a)
```

```errors
float literal 2.5 meets u8: write a to f64
```

```ents
func f(a4: u16) -> bool => 2.0 > a4 | 1:u16
```

```errors
float literal 2.0 meets u16: write (a4 | 1:u16) to f64
```

```ents
func f(a5: u32) -> u32 {
  let a = if a5 > 1 { a5 } else { 1.0 }
  return a5
}
```

```errors
float literal 1.0 meets u32: write a5 to f64
```

```ents
func f(a5: u32, b: f32) -> u32 {
  let a = if a5 > 1 { b } else { a5 }
  return a5
}
```

```errors
an integer never becomes a float implicitly: write a5 to f32
```

```ents
func f(a: u8) -> f64 => min(1.5, a)
```

```errors
float literal 1.5 meets u8: write a to f64
```

```ents
func f(a: u8, b: f64) -> f64 => max(b, a)
```

```errors
an integer never becomes a float implicitly: write a to f64
```

```ents
func f(a5: u32, b: f32) -> u32 {
  let a = if a5 > 1 { 1.5 } elif a5 > 2 { b } else { a5 + 1 }
  return a5
}
```

```errors
an integer never becomes a float implicitly: write (a5 + 1) to f32
```

```ents
func f(a5: u32, b: f32) -> u32 {
  let a = if a5 > 1 { 1 } else { b }
  return a5
}
```

```errors
integer literal at f32: write 1.0
```

## A float literal for an `f32`

A literal by itself is rounded to the `f32`. What an operator or a builtin computes is the `f32` exactly, and so is each literal it is computed from, and the negation of a literal in parentheses. The branches of an `if` each say what is wrong with them. An error is said once at a place.

```ents
func e5() -> f32 {
  let v10: f32 = -(0.1)
  return v10
}
```

```errors
cannot assign float(-0.1) to f32: not exactly representable
```

```ents
func e5() -> f32 {
  let v10: f32 = -0.1
  return v10
}
```

```ents
func e5() -> f32 {
  let v10: f32 = max(0.1, 1.0)
  return v10
}
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f1(c: bool) -> f32 {
  return if c { abs(0.1) } else { 1.0 }
}
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f9(a10: f32, c: bool) -> f32 {
  a10 -= if c { -1.0 } else { min(0.1, 0.5) }
  return a10
}
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f9(c: bool) -> f32 => if c { 0.1 } else { 0.2 }
```

```ents
func f9(c: bool) -> f32 => if c { abs(0.1) } else { -(0.2) }
```

```errors
cannot assign float(0.1) to f32: not exactly representable
cannot assign float(-0.2) to f32: not exactly representable
```

```ents
func f() -> f32 => 0.1 * 10.0
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f() -> f32 => 0.1 * 2.0
```

```errors
cannot assign float(0.2) to f32: not exactly representable
```

```ents
func g(a: f32) -> f32 => a
func f() -> f32 => g(max(0.1, 1.0))
```

```errors
argument 1: cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f(a: f32) -> f32 => a * -(0.1)
```

```errors
cannot assign float(-0.1) to f32: not exactly representable
```

```ents
func f(a: f32) -> f32 => a * max(0.1, 0.5)
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f(a: f32) -> f32 => a * 0.1 + -0.3
```

```ents
func f() -> f32 => (0.1) * 10.0
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f() -> f32 => -(-0.5)
```

```ents
def k = 0.1
func f() -> f32 => -k
```

```ents
def k = 0.1
func f() -> f32 => k * 10.0
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
global g: f32 = max(0.1, 0.5)
```

```errors
cannot assign float(0.1) to f32: not exactly representable
```

```ents
func f(c: bool) -> f64 => if c { abs(0.1) } else { -(0.2) * max(0.1, 0.3) }
```

```ents
def k1 = -(-2)
func f5() -> u32 => max(k1, k1)
```

```errors
cannot assign int(-2) to u32
```

## A statement that always traps

An `assert` of what is false as it is written, and an integer divided by a constant zero of its type, end the path they are on: a variable needs no value past them, and a body that ends there gives nothing back.

```ents
func f3() -> (r7: i32) {
  r7 = 1
  assert false
}
```

```ents
def k1 = false
func e23() -> (r24: bool) {
  assert k1
}
```

```ents
func f() -> u32 { assert false }
```

```ents
func f(a: u32) -> (r: u32) {
  assert false
  r = a
}
```

```ents
func f(a: u32) -> (r: u32) {
  if a > 1 { assert false } else { r = 2 }
}
```

```ents
func f(a: u32) -> (r: u32) {
  loop { assert 1 > 2 }
}
```

```ents
func f(a: u32) -> u32 {
  let x: u32
  if a > 1 { assert false } else { x = 2 }
  return x
}
```

```ents
func f() -> (r: u32) { assert true }
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func f() -> (r: u32) { assert true && false }
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func f() -> (r: u32) { assert !true }
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func f() -> (r: u32) { assert 1:u32 > 2 }
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func f(a: u32) -> (r: u32) {
  r = a / 0:u32
}
```

```ents
func f(a: u32) -> (r: u32) {
  let x = a / 0:u32
}
```

```ents
func f(a: u32) -> (r: i32) {
  let x = (1.5:f64) to i32
}
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func g() {}
func f() -> (r: i32) {
  defer g()
  r = 1
  assert false
}
```

```ents
func f() -> i32 {
  func n() -> (r: i32) { assert false }
  return n()
}
```

```ents
func f(a: i32) {
  assert false
  a = 2
}
```

```ents
func f(a: u32) -> (r: u32) {
  a /= 0:u32
}
```

```ents
func f(a: u32) -> (r: u32) {
  let x = a % 0:u32
}
```

```ents
func f(a: u32) -> (r: u32) {
  if a / 0:u32 > 1 { r = 1 }
}
```

```ents
func f(a: u32) -> u32 => a / 0:u32
```

```ents
func f(a: u32) -> u32 { return a / 0:u32 }
```

```ents
def z = 0:u32
func f(a: u32) -> (r: u32) {
  let x = a / z
}
```

```ents
func f(a: u32) -> (r: u32) {
  let x = 1:u32 / 0:u32
}
```

## A function's name as an operand

A function has no value. An operator and a cast say so with its type, `&&` and `||` of the operand that is no bool, and every other place of the name.

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t1(x: bool) -> bool => x == v
```

```errors
'==' cannot be applied to bool and func(a: i32): 'v' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t2(x: i32) -> i32 => r + x
```

```errors
'+' cannot be applied to func() -> (r: u32) and i32: 'r' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t3(x: i32) -> i32 => (u) << x
```

```errors
'<<' cannot be applied to func(a: u8, b: f64) -> bool and i32: 'u' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t4(x: i32) -> i32 => x << w
```

```errors
'<<' cannot be applied to i32 and func() -> i64: 'w' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t5(x: i32) -> bool => u && x
```

```errors
operand of '&&' must be bool, not func(a: u8, b: f64) -> bool
operand of '&&' must be bool, not i32
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t6(x: i32) -> bool => !u
```

```errors
'u' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t7(x: i32) -> i32 => -w
```

```errors
'w' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t8(x: i32) -> i32 => v + r
```

```errors
'+' cannot be applied to func(a: i32) and func() -> (r: u32): 'v' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t9(x: i32) -> i32 => (v) as i32
```

```errors
cannot cast func(a: i32) to i32: 'v' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t10(x: f32) -> i32 => v to i32
```

```errors
cannot cast func(a: i32) to i32: 'v' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t11(x: f32) -> i32 => 1.5 + nope + v
```

```errors
unknown identifier 'nope'
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t12(x: f32) -> i32 { x += v
 return 1 }
```

```errors
'v' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t13(x: f32) -> i32 => v + 1.5:f32
```

```errors
'+' cannot be applied to func(a: i32) and f32: 'v' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t14(x: bool) -> i32 => (if x { v } else { 1 })
```

```errors
'v' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t15(x: bool) -> i32 => abs(v)
```

```errors
'v' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t16(x: i32) -> i32 => v:i32
```

```errors
'v' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t17(x: i32) -> i32 => x + min
```

```errors
unknown identifier 'min'
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
global g: i32 = 1 + r
```

```errors
'+' cannot be applied to int(1) and func() -> (r: u32): 'r' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
def d = u | 1
```

```errors
'|' cannot be applied to func(a: u8, b: f64) -> bool and int(1): 'u' is a function, which has no run-time value yet
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t18(x: bool) -> bool => x || u
```

```errors
operand of '||' must be bool, not func(a: u8, b: f64) -> bool
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t19(x: bool) -> bool => u || u
```

```errors
operand of '||' must be bool, not func(a: u8, b: f64) -> bool
operand of '||' must be bool, not func(a: u8, b: f64) -> bool
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t21(x: i32) -> bool => (v as i32) > 1.5
```

```errors
cannot cast func(a: i32) to i32: 'v' is a function, which has no run-time value yet
float literal 1.5 meets i32: write (v as i32) to f64
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t22(v: i32) -> i32 => v + 1
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t23() -> i32 { let v = 1
 return v + 1 }
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t24(x: i32) -> i32 => x + r(1)
```

```errors
'r' expected 0 arguments, got 1
mismatched operands for '+': i32 and u32 (write a cast, as in x as T)
```

```ents
func v(a: i32) { }
func r() -> (r: u32) { r = 1 }
func u(a: u8, b: f64) -> bool => true
inline func w() -> i64 => 1
func t25(x: u32#8) -> i32 => x + u
```

```errors
'+' cannot be applied to u32#8 and func(a: u8, b: f64) -> bool: 'u' is a function, which has no run-time value yet
```

## Code nothing reaches, a cast to the same type, a NaN under `min` and `max`

The branches of an `if` that nothing reaches are read as elsewhere: one that ends gives its value. A cast to the type a value has is the value as it is, and a bool is an unsigned integer of one bit. `min` and `max` of a NaN are the canonical one. A method call of a builtin on constants is computed as the call is.

```ents
func e8() -> i32 {
  assert false
  return if 4 { 6 } else { 7 }
}
```

```errors
condition must be bool, not int(4)
```

```ents
func e8(c: bool) -> i32 {
  assert false
  return if c { 6 } else { 7 }
}
```

```ents
test "t8" {
  assert false
  assert if 1 { true } else { true }
}
```

```errors
condition must be bool, not int(1)
```

```ents
func f() {
  assert false
  if 1 { 1 } else { 4294967295 }:u32
}
```

```errors
condition must be bool, not int(1)
```

```ents
func e8(c: bool) -> i32 {
  assert false
  let x = if c { return 1 } else { 7 }
  return x
}
```

```ents
func e8(c: bool) -> i32 {
  return 1
  let x: i32 = if c { 6 } else { 7 }
}
```

```ents
func e8(c: bool) -> i32 {
  assert false
  let x: i32
  let y = if c { x } else { 7 }
  return y
}
```

```ents
func e7() -> u64 {
  return -(1.5 / 0.1:f64) within u64
}
```

```errors
-15 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551601:u64
```

```ents
func f10() -> i16 {
  if 1.0 > max((-11:i64) asbits f64, 1.0) { }
  return 1
}
```

```ents
export inline func f6(a7: u8) -> (r15: u16) {
  r15 = 1
  let v18 = 1 | (1 * a7) as u8
}
```

```ents
func f5(a6: u32, a7: i8) -> f32 {
  return 1.0
}
func f11(b: bool) -> f64 {
  return 1.f5(b as i8)
}
```

```ents
func f() -> f32 => (2.0:f32).max(1.0)
```

```ents
func f() -> f32 => max(2.0:f32, 1.0)
```

```ents
func f(w: u32, a: i16) -> i16 {
  a = (w to i16).min(-2)
  return a
}
```

```ents
func f(w: u32, a: i16) -> i16 {
  a = min(w to i16, -2)
  return a
}
```

```ents
global g2 = false
func f() -> bool => 1 != max(g2 as u16, 1)
```

```ents
func f(b: bool, c: bool) -> i32 => (b as i8) + (c as u16) as i32
```

```ents
func f(b: bool) -> u16 => max(b as u16, 1)
```

```ents
func f(a: u8, b: u8) -> u8 => ((a + b) as u8) / 2
```

```ents
func f(a: i8, b: i8) -> i32 => ((a * b) as i8) as i32
```

A conversion inside a cast to the type it gives is there all the same, and the cast is nothing.

```ents
export func a(x: f64) -> i32 => (x to i32) as i32
export func b(x: f32, n: u32) -> u32 =>
  ((x to u32)
    as u32) + n
```

```ents same-wasm
export func a(x: f64) -> i32 => x to i32
export func b(x: f32, n: u32) -> u32 => (x to u32) + n
```

```ents
func f(a: u8, b: u8) -> u8 => ((a + b) to u8) / 2
```

```ents
func f() -> f64 => min(1.0, (-11:i64) asbits f64)
```

```ents
func f() -> f64 => max((-11:i64) asbits f64, (-12:i64) asbits f64)
```

```ents
func f() -> f32 => max((-11:i32) asbits f32, 1.0)
```

```ents
func f() -> u8 => (300.5:f64) within u8
```

```errors
(300.5:f64) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((300.5:f64) within u32, 255) as u8
```

```ents
func f() -> u32 => (-1.0:f64) within u32
```

```ents
func f() -> u8 => 300.0 within u8
```

```errors
300.0 within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min(300.0 within u32, 255) as u8
```

```ents
func f() -> u8 => (0.0:f64 / 1.0) within u8
```

```errors
(0.0:f64 / 1.0) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((0.0:f64 / 1.0) within u32, 255) as u8
```

```ents
func f() -> u8 => (200.5:f64) within u8
```

```errors
(200.5:f64) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min((200.5:f64) within u32, 255) as u8
```

```ents
func f() -> i64 => -(1.5:f32) within i64
```

```ents
func f() -> u8 => (300.0:f64) to u8
```

```ents
func f() -> u8 => (200.5:f64) to u8
```

```ents
func f() -> u8 => ((-11:i64) asbits f64) within u8
```

```errors
((-11:i64) asbits f64) within u8 on an f64 has no wasm instruction: saturate to 32 bits, then to u8's range, min(((-11:i64) asbits f64) within u32, 255) as u8
```

## A step on a number that is known

An integer step whose operands are known has to fit its type, also where they are computed when the program runs: the cast of float arithmetic on constants is such a number.

```ents
func f() -> u64 => -(15:u64)
```

```errors
-15 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551601:u64
```

```ents
func f() -> u64 => -(1.5 / 0.1:f64) within u64
```

```errors
-15 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551601:u64
```

```ents
func f() -> u64 => -(15.0:f64) within u64
```

```errors
-15 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551601:u64
```

```ents
func f() -> u64 => (1.5 / 0.1:f64) within u64
```

```ents
func f() -> u64 => -((1.5 / 0.1:f64) within u64)
```

```errors
-15 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551601:u64
```

```ents
func f() -> i64 => -(1.5 / 0.1:f64) within i64
```

```ents
func f() -> u64 => -(1.5 / 0.5:f64) to u64
```

```errors
-3 does not fit u64: a constant does not wrap. To wrap, write 18446744073709551613:u64
```

```ents
func f(a7: u8) -> u8 {
  let v18 = 1 | (1 * a7) as u8
  return v18
}
```

```ents
func f(a7: u8) -> u8 {
  let v18 = 1 | ((1 * a7) as u8)
  return v18
}
```

```ents
func f(a7: u8) -> u8 {
  let v18 = (a7 + a7) as u8
  return v18 / 2
}
```

```ents
func f(a7: u8) -> u8 => 1 | (a7 * 3) as u8
```

```ents
func f() -> u8 => ((1.5 / 0.5:f64) to u8) + 255:u8
```

```errors
258 does not fit u8: a constant does not wrap. To wrap, write 2:u8
```

```ents
func f() -> u8 => ((1.5 / 0.5:f64) to u8) + 250:u8
```

```ents
func f() -> i8 => ((2.5 * 4.0:f32) to i8) * 100:i8
```

```errors
1000 does not fit i8: a constant does not wrap. To wrap, write -24:i8
```

```ents
func f() -> u8 => ((2.5 * 4.0:f32) to u8) << 6
```

```errors
640 does not fit u8: a constant does not wrap. To drop the bits past it, write 0x80:u8
```

## The names an unknown one is like

The names offered are those the place sees: each block's functions, then its variables, from the innermost block outwards and through the functions around a nested one, then the module's. A loop's variable is no `let` to point at once its loop has ended. A nested function is no variable to assign.

```ents
test "g" {
  func see() { seen += x }
}
```

```errors
unknown identifier 'seen' — did you mean 'see'?
unknown identifier 'x'
```

```ents
func f(n: u32) -> (total: u32) {
  total = 1
  func add() { total += k }
}
```

```errors
unknown identifier 'k' — did you mean 'n'?
```

```ents
func f() -> u32 {
  for j in n { }
    j += 1
}
```

```errors
unknown identifier 'n' — did you mean 'f'?
unknown identifier 'j' — did you mean 'f'?
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
func f(c: bool) -> u32 {
  if c { let jj = 1 }
  return jj
}
```

```errors
unknown identifier 'jj': the let at 2:14 is seen to the end of its block only
```

```ents
func f(c: bool) -> u32 {
  func helper() -> u32 => 1
  return helpe()
}
```

```errors
unknown identifier 'helpe' — did you mean 'helper'?
```

```ents
func f(ab: u32) -> u32 {
  let ac = 1
  func ad() -> u32 => 1
  let ae = 2
  return aa
}
```

```errors
unknown identifier 'aa' — did you mean 'ad'?
```

```ents
func f(ab: u32) -> u32 {
  func inner(ab: u32) -> u32 => aa
  return inner(1)
}
```

```errors
'ab' is already declared: a parameter of a nested function cannot reuse the name of a parameter (first declared at 1:8)
unknown identifier 'aa' — did you mean 'ab'?
```

```ents
test "t" {
  def limit = 3
  assert limi == 3
}
```

```errors
unknown identifier 'limi' — did you mean 'limit'?
```

```ents
test "g" {
  func helper() -> u32 => 1
  test "leaf" {
    assert helpe() == 1
  }
}
```

```errors
unknown identifier 'helpe' — did you mean 'helper'?
```

```ents
func f() -> u32 {
  while true { let q = 1 }
  loop { let w = 1
    break }
  return q + w
}
```

```errors
unknown identifier 'q': the let at 2:20 is seen to the end of its block only
unknown identifier 'w': the let at 3:14 is seen to the end of its block only
```

```ents
func f() -> u32 {
  do { let q = 1 }
  for i in 3 { let z = i }
  return q + z + i
}
```

```errors
unknown identifier 'q': the let at 2:12 is seen to the end of its block only
unknown identifier 'z': the let at 3:20 is seen to the end of its block only
unknown identifier 'i' — did you mean 'f'?
```

```ents
func f(ab: u32) -> u32 {
  let ac = 1
  let ae = 2
  return aa
}
```

```errors
unknown identifier 'aa' — did you mean 'ac'?
```

```ents
func x() -> u32 {
  func get() -> u32 => 1
  get = 2
  return 1
}
```

```errors
cannot assign to 'get': it is not a variable
```

```ents
func g() {}
func x() -> u32 {
  g = 2
  return 1
}
```

```errors
cannot assign to 'g': it is not a variable
```

```ents
def k2 = 1
func f6() -> u32 {
  let k2: u32 = 5
  return k2
}
```

```errors
'k2' is already declared in this scope (first declared at 1:5)
```

```ents
global k2 = 1
func f6() -> i32 {
  let k2: i32 = 5
  k2 = 7
  return k2
}
```

```errors
'k2' is already declared in this scope (first declared at 1:8)
```

## A value refused where it is has its type all the same

A value refused the type written on it is of that type for what it is an operand of, and a refused `!` is a bool. A global's value that is computed where the program runs is said to be no constant, whether or not the global's type takes it. The second parameter of a name is what the name reads as, and the name is offered where the first was.

```ents
global g = 4:bool + 1
```

```errors
cannot assign int(4) to bool
'+' cannot be applied to bool: cast it to an integer first
```

```ents
global g = 4:f32 == 4
```

```errors
integer literal at f32: write 4.0
integer literal at f32: write 4.0
```

```ents
func f(a: u8) -> u8 => a + 300:u8
```

```errors
cannot assign int(300) to u8
```

```ents
func f(a: u8) -> f64 => nope:u32 + 1.5
```

```errors
unknown identifier 'nope'
float literal 1.5 meets u32: write ((nope):u32) to f64
```

```ents
global g: u8 = 300:u8 + 1
```

```errors
cannot assign int(300) to u8
```

```ents
def k = 300:u8
func f() -> u8 => k
```

```errors
cannot assign int(300) to u8
```

```ents
def g = !1
```

```errors
operand of '!' must be bool, not int(1)
def value must be a compile-time constant
```

```ents
func f() -> f32 => abs(!1)
```

```errors
operand of '!' must be bool, not int(1)
abs requires a numeric type, got bool
```

```ents
global g: bool = !1
```

```errors
operand of '!' must be bool, not int(1)
global initializer must be a compile-time constant
```

```ents
func f() -> u32 {
  if !1 { return 1 }
  return 2
}
```

```errors
operand of '!' must be bool, not int(1)
```

```ents
global g2: u8 = 1 < 1
```

```errors
cannot assign bool to u8
global initializer must be a compile-time constant
```

```ents
global g2: u8 = 1.5
```

```errors
cannot assign float(1.5) to u8
```

```ents
global g2: u8 = true && false
```

```errors
cannot assign bool to u8
global initializer must be a compile-time constant
```

```ents
func c(c: u32, b: u32, c: u32) -> u16 => a
```

```errors
parameter 'c' is declared twice
unknown identifier 'a' — did you mean 'c'?
```

```ents
func c(c: u32, b: u32, c: f32) -> u32 => c
```

```errors
parameter 'c' is declared twice
cannot assign f32 to u32
```

```ents
inline func bump(by: u32) -> u32 {
  let x = by + 1
  return x
}
func f(n: u32, c: bool) -> u32 {
  defer bump(1)
  let a = bump(n)
  if c { return a }
  defer bump(2)
  let b = bump(a)
  return b
}
```

## Branches that do not agree, and the locals of a deferred call

A literal among branches that are no numbers agrees with none of them, and a branch with no value leaves the `if` without one. The types of a disagreement are listed as a set, sorted. An integer and a float among the branches are said at the integer, whatever else is among them. A float literal in a branch of an `if` that an operation is computed from has to be the f32 exactly. The locals of an inline call that is deferred stand where a `let` written at the `defer` would, each further copy after the one before it, and where a `return`, a `break` or a `continue` runs them they are written before its condition and its value.

```ents
func f2(c: bool) -> f32 => max(if c { 1.0 } else { 0.1 }, 1.5)
```

```errors
cannot assign float(1|0.1) to f32: not exactly representable
```

```ents
func f2(c: bool) -> f32 => (if c { 1.0 } else { 0.1 }) * 2.0
```

```errors
cannot assign float(2|0.2) to f32: not exactly representable
```

```ents
func f2(c: bool) -> f32 => if c { 1.0 } else { 0.1 }
```

```ents
test "t7" {
  assert if true { true } else { if true { } }
}
```

```errors
condition must be bool, not ()
```

```ents
func f(c: bool) -> u32 {
  let x = if c { 1 } else { if c { } }
  return 2
}
```

```ents
test "t3" {
  def k4 = true
  assert if true { k4 } else { 1 }
}
```

```errors
branches have different types: bool and int(1) (cast one explicitly)
```

```ents
func f(c: bool, d: bool) -> bool => if c { 1 } elif d { d } else { 2 }
```

```errors
branches have different types: bool, int(1) and int(2) (cast one explicitly)
```

```ents
func f(c: bool, d: bool) -> bool => if c { 1.5 } else { d }
```

```errors
branches have different types: bool and float(1.5) (cast one explicitly)
```

```ents
inline func f5(a6: u8) -> i32 => 1
func e12() -> i32 {
  defer f5(3)
  return f5(1)
}
```

```ents
inline func bump(by: u32) -> u32 {
  return 1
}
func f(n: u32) -> u32 {
  defer bump(1)
  return n.bump()
}
```

```ents
func g(x: u32) {}
func f(n: u32) -> u32 {
  defer g(max(n, 3))
  return min(n, 7) + max(n, 2)
}
```

```ents
inline func bump(by: u32) -> u32 => by + 1
func f(n: u32, c: bool) -> u32 {
  defer bump(1)
  if c { return bump(n) }
  defer bump(2)
  return bump(n) + bump(3)
}
```

```ents
inline func bump(by: u32) -> u32 {
  let x = by + 1
  return x
}
func f(n: u32, c: bool) -> u32 {
  defer bump(1)
  let a = bump(n)
  if c { return a }
  defer bump(2)
  let b = bump(a)
  return b
}
```

```ents
inline func f5(a6: u8) -> i32 => 1
func e12(c: bool) -> i32 {
  defer f5(3)
  if c { return f5(1) }
  return f5(2)
}
```

```ents
inline func f5(a6: u8) -> i32 => 1
func e12(c: bool) -> i32 {
  while c {
    defer f5(3)
    break when f5(1) == 1
    continue when f5(2) == 1
    return f5(4) when c
  }
  return 2
}
```

```ents
inline func f5(a6: u8) -> i32 => 1
func e12(c: bool) -> i32 {
  defer f5(3)
  return f5(4) when f5(5) == 1
  return 2
}
```

```ents
inline func f5(a6: u8) -> i32 => 1
func e12(c: bool) {
  for i in 3 {
    defer f5(3)
    if c { f5(6) }
  }
  defer f5(7)
  if c { return }
  f5(8)
}
```

```ents
func g(x: u32) {}
func f(n: u32, c: bool) -> u32 {
  defer g(clz(n) + popcnt(n))
  return min(n, 7) + max(n, 2) when min(n, 3) == max(n, 1)
  return max(n, 9)
}
```

```ents
func f(c: bool, d: bool) -> u32 {
  let x = if c { 1 } elif d { d } else { 2.5 }
  return 1
}
```

```errors
branches have different types: bool, float(2.5) and int(1) (cast one explicitly)
```

```ents
func f(c: bool) -> u32 {
  let x = if c { 1 } else { }
  return 1
}
```

```ents
func f(c: bool, d: bool, e: u8) -> u32 {
  let x = if c { 1 } elif d { d } else { e }
  return 1
}
```

```errors
branches have different types: bool, int(1) and u8 (cast one explicitly)
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { c } elif d { x } else { y }
  return 1
}
```

```errors
an integer never becomes a float implicitly: write x to f32
```

```ents
func f(c: bool, d: bool, x: u8, y: f32, z: i64) -> u32 {
  let v = if c { z } elif d { x } else { y }
  return 1
}
```

```errors
an integer never becomes a float implicitly: write z to f32
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { 1 } elif d { x } else { y }
  return 1
}
```

```errors
an integer never becomes a float implicitly: write x to f32
```

```ents
func f(c: bool, d: bool, x: u8, y: i32) -> u32 {
  let v = if c { 1.5 } elif d { x } else { y }
  return 1
}
```

```errors
float literal 1.5 meets u8: write x to f64
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { x } elif d { c } else { y }
  return 1
}
```

```errors
an integer never becomes a float implicitly: write x to f32
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { y } elif d { x } else { c }
  return 1
}
```

```errors
an integer never becomes a float implicitly: write x to f32
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { y } elif d { c } else { 2.5 }
  return 1
}
```

```errors
branches have different types: bool, f32 and float(2.5) (cast one explicitly)
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> u32 {
  let v = if c { 1 } elif d { c } elif x > 1 { x } else { y }
  return 1
}
```

```errors
branches have different types: bool, f32, int(1) and u8 (cast one explicitly)
```

```ents
func f(c: bool, d: bool, x: u8, y: f32) -> bool => if c { x } elif d { c } else { 2.5 }
```

```errors
branches have different types: bool, float(2.5) and u8 (cast one explicitly)
```

## A cast that is written, and widened by its place

A cast to a wider type is written, so its place widens the type it names: the sign is extended for an `i32`, also where the value under the cast has none.

```ents
func f(a: u8) -> i64 { return a as i32 }
func g(a: u16) -> i64 => (a as i32) as i64
func h(a: u8, b: i16, c: bool) -> i64 => if c { a } else { b }
test "each is the number it was" {
  assert f(255) == 255 && g(65535) == 65535
  assert h(255, -1, true) == 255 && h(255, -1, false) == -1
}
```

## A cast that is written, and widened by its place

A cast to a wider type is written, so its place widens the type it names: the sign is extended for an `i32`, also where the value under the cast has none.

```ents
func f(a: u8) -> i64 { return a as i32 }
func g(a: u16) -> i64 => (a as i32) as i64
func h(a: u8, b: i16, c: bool) -> i64 => if c { a } else { b }
test "each is the number it was" {
  assert f(255) == 255 && g(65535) == 65535
  assert h(255, -1, true) == 255 && h(255, -1, false) == -1
}
```

## A trap ends the path it is on, where it is

A trap ends its path where it stands, as a `return` in a value does: what is computed after it in the same statement is not reached. It ends no other path: the condition of an `elif`, the value of a branch and the right side of `&&` may not run, and what follows is reached by the paths where they do not. Where every path traps, nothing follows. A deferred call that traps ends each way out of its block, where it runs, and not the block it stands in. Unlike a way out of a block, a trap leaves a branch its value: `if c { x / (0:u32) } else { 5 }` is a `u32`; where the branch has none, the trap stands in for it.

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if d {
    if c { x = 2000 } elif x / (0:u32) > 1 { k = 1 }
  } else { k = 1 }
  return k
}
test "t" { assert f(true, true, 3) == 0 }
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if d { let q: u32 = if c { 2 } elif x / (0:u32) > 1 { 4 } else { 5 } } else { k = 1 }
  return k
}
test "t" { assert f(true, true, 3) == 0 }
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if d { if c { let j = 1:u32 } elif x / (0:u32) > 1 { k = 1 } else { k = 2 } } else { k = 1 }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  let q: bool = c || (if x / (0:u32) > 1 { true } else { false })
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  defer g(x / (0:u32))
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(d: bool, x: u32) -> u32 {
  let k: u32
  return x / (0:u32) when d
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(d: bool, x: u32) -> u32 {
  let k: u32
  while d { x /= 0:u32 }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func g(x: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  while c { defer g(x / (0:u32)) }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func g(a: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  defer g(x / (0:u32))
  defer g(k)
  x = 1
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func g(a: u32, b: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  defer g(k, x / (0:u32))
  x = 1
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  while !c || x / (0:u32) > 1 { return k }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  k /= 0:u32
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  k += x / (0:u32)
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func f(c: bool, x: u32) -> (r: u32) {
  return when c
  assert false
}
```

```errors
'r' may be unassigned here: assign it on every path before returning
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  if d { defer g(x / (0:u32)) } else { k = 1 }
  return k
}
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if d { let q: u32 = if c { x / (0:u32) } else { x / (0:u32) } } else { k = 1 }
  return k
}
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if d { if x / (0:u32) > 1 { let j = 1:u32 } } else { k = 1 }
  return k
}
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 3 } elif x / (0:u32) > 1 { let j = 1:u32 }
  return k
}
```

```ents
func f(c: bool, d: bool, x: u32) -> u32 {
  let k: u32
  let q: u32 = if c { k = 3  1 } elif x / (0:u32) > 1 { 4 } else { 5 }
  return k + q
}
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  do { defer g(x / (0:u32))  break when d  k = 1 }
  return k
}
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  loop { if x / (0:u32) > 1 { break } }
  return k
}
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  while x / (0:u32) > 1 { k = 1 }
  return k
}
```

```ents
func g(x: u32) {}
func f(d: bool, x: u32) -> u32 {
  let k: u32
  let m: u32
  if x / (0:u32) > 1 { return m }
  return k
}
```

```ents
func g(x: u32) -> u32 => x
func f(d: bool, x: u32) -> u32 {
  let k: u32
  let a = g(x / (0:u32)) + k
  return k
}
```

```ents
func f(d: bool, x: u32) -> u32 {
  let k: u32
  let v = if x / (0:u32) > 1 { let j = k  1:u32 } else { return k }
  return k
}
```

```ents
func f(d: bool, x: u32) -> u32 {
  let k: u32
  for i in x / (0:u32) { k = 1 }
  return k
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  return k when x / (0:u32) > 1
  return k
}
```

```ents
func h(a: u32, b: u32) -> u32 => a
func f(c: bool, x: u32) -> u32 {
  let k: u32
  return h(x / (0:u32), k)
}
```

```ents
func g(x: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  loop { defer g(x / (0:u32))  if c { break }  k = 1  return 2 }
  return k
}
```

```ents
func g(x: u32) {}
func f(c: bool, x: u32) -> u32 {
  defer g(x / (0:u32))
}
```

```ents
func g(x: u32) {}
func f(c: bool, x: u32) -> u32 {
  let q = if c { defer g(x / (0:u32))  3:u32 } else { 5 }
  return q
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let q = if c { let y = x / (0:u32) } else { 5:u32 }
  return q
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let q = if c { let y = x / (0:u32)  y } else { 5 }
  return q
}
```

```ents
func f(c: bool, x: u32) -> (r: u32) {
  if c { x = x / (0:u32) } else { r = 1 }
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  let b = x / (0:u32) > 1 && k > 1
  return 1
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let q = if c { assert false  3:u32 } else { 5 }
  return q
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  let q = if c { k = 1  3:u32 } else { assert false  5 }
  return q + k
}
```

```ents
func g(a: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  defer g(k)
  defer g(x / (0:u32))
  x = 1
}
```

```ents
func g(a: u32, b: u32) {}
func f(c: bool, x: u32) -> u32 {
  let k: u32
  defer g(x / (0:u32), k)
  x = 1
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  loop { break when c  assert false }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
func f(c: bool, x: u32) -> u32 {
  if c { let y = x / (0:u32) } else { 5 }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

## What is written after a way out

What follows a way out in a branch is a statement that nothing reaches, and no value of the `if`, also where it is an `if` itself: it takes no type from the others, and gives none.

```ents
func f(x: u32, y: u32) -> u32 {
  let z: u32 = if y < 4 { return 1 } else {
    return 8
    if y < 7 { 3 } else { y }
  }
  return z
}
test "each branch leaves" { assert f(5, 5) == 8 && f(5, 1) == 1 }
```

```ents
func f(y: u32) -> u8 {
  let z = if y < 4 { 1:u8 } else {
    return 8
    if y < 7 { 3000 } else { 2.5 }
  }
  return z
}
test "one gives the value" { assert f(5) == 8 && f(1) == 1 }
```

```ents
func f(x: u32, y: u32) -> u32 {
  loop {
    let z = if y < 4 { break } else {
      if x < 3 { return 2 } else {
        return 8
        (if y < 7 { if x < 4 { 5 } else { 6 } } else { y })
      }
    }
  }
  return 4
}
test "an if in it that leaves" { assert f(1, 5) == 2 && f(5, 5) == 8 && f(5, 1) == 4 }
```

## An if whose every branch leaves, where a value goes

An `if` whose branches all leave, by a `return`, a `break` or a `continue`, never gives a value, so it can stand where a value of any type goes: a `let` with a type, an argument, a result, an assignment. It has no type of its own, so an operator refuses it. A branch that ends in a trap does not leave: with no value, it is an `if` with none.

```ents
func f(x: u32) -> u32 {
  let z: u32 = if x > 1 { return 1 } else { return 2 }
  return z
}
```

```ents
func g(x: u32) -> u32 => x
func f(x: u32) -> u32 {
  return g(if x > 1 { return 1 } else { return 2 })
}
```

```ents
func f(x: u32) -> u32 => if x > 1 { return 1 } else { return 2 }
```

```ents
func f(x: u32) -> u32 {
  let z: u32
  z = if x > 1 { return 1 } else { return 2 }
  return z
}
```

```ents
func f(x: u32) -> u32 {
  return if x > 1 { return 1 } else { return 2 }
}
```

```ents
func f(x: u32) -> u32 {
  let z = 0:u32
  z += if x > 1 { return 1 } else { return 2 }
  return z
}
```

```ents
func f(x: u32) -> u32 {
  let y = (if x > 1 { return 1 } else { return 2 }):u32
  return y
}
```

```ents
func f(x: u32) -> u32 {
  loop { let y: u64 = if x > 1 { break } else { continue }  x += 1 }
  return 3
}
```

```ents
func f(x: u32) -> u32 {
  let y: u64 = if x > 1 { return 3 } elif x > 5 { return 4 } else { return 5 }
  return 3
}
```

```ents
func f(x: u32) -> u32 {
  let y: u64 = if x > 1 { if x > 7 { return 3 } else { return 5 } } else { return 5 }
  return 3
}
```

```ents
func f(x: u32) -> u32 {
  let y: u32 = if x > 1 { return 1 } else { loop { x += 1 } }
  return 3
}
```

```ents
func f(x: u32) -> u32 {
  let y = if x > 1 { if x > 7 { return 3 } else { return 5 } } else { 5:u32 }
  return y
}
```

```ents
func g() {}
func f(x: u32) -> u32 {
  let y: u32 = if x > 1 { defer g()  return 3 } else { defer g()  return 5 }
  return y
}
```

```ents
func f(x: u32) -> u32 {
  return x.min(if x > 1 { return 1 } else { return 2 })
}
```

```errors
min requires a numeric type, got ()
```

```ents
func f(x: u32) -> u32 {
  let y = if x > 1 { return 1 } else { return 2 }
  let z: u32 = y
  return z
}
```

```errors
cannot assign () to u32
```

```ents
global g: u32 = 1
func f(x: u32) -> u32 {
  g = if x > 1 { return 1 } else { return 2 }
  return g
}
```

```ents
func f(x: u32) -> u32 {
  let y: f32 = if x > 1 { assert false } else { return 5 }
  return 3
}
```

```errors
cannot assign () to f32
```

```ents
func f(x: u32) -> u32 {
  let y: u32 = if x > 1 { let q = x / (0:u32) } else { return 5 }
  return y
}
```

```errors
cannot assign () to u32
```

## A number computed from floats is a constant too

Float arithmetic on constants is left to run, but what it gives is known. An integer cast from it is a constant where one is checked: a shift count, and a divisor of zero, which traps and ends the path it is on.

```ents
func f(x: u32) -> u32 => x << (1.0:f64 - 3.0:f64) to i32
```

```errors
shift count -2 is negative
```

```ents
func f(x: i32) -> i32 => x << ((100.0:f64 + 1.0:f64) within i32)
```

```errors
shift count 101 is not below the width of i32, 32 bits
```

```ents
func f(x: u32) -> u32 => x << ((100.0:f64 + 1.0:f64) within u32)
```

```errors
shift count 101 is not below the width of u32, 32 bits
```

```ents
func f(x: u32) -> u32 => x >> ((30.0:f64 + 1.0:f64) to u32)
```

```ents
func f(x: u32) -> u32 => x <<< ((30.0:f64 + 2.0:f64) to u32)
```

```errors
shift count 32 is not below the width of u32, 32 bits
```

```ents
func f(x: i64) -> i64 => x >> ((60.0:f64 + 4.0:f64) to i64)
```

```errors
shift count 64 is not below the width of i64, 64 bits
```

```ents
func f(x: i64) -> i64 => x >> (floor(64.5:f64) to i64)
```

```ents
func f(x: u32) -> u32 => x << (((1.0:f64 - 3.0:f64) to i32) as u32)
```

```errors
shift count 4294967294 is not below the width of u32, 32 bits
```

```ents
func f(x: u32) -> u32 => x << (sqrt(1024.0:f64) to u32)
```

```ents
func f(x: u32) -> u32 => x >> (((1.0:f64 - 1.0:f64) to u32) + 40)
```

```errors
shift count 40 is not below the width of u32, 32 bits
```

```ents
func f(x: i32) -> i32 => x << (-1:i32 - (((1.0:f64 - 1.0:f64) to u32) to i32))
```

```errors
shift count -1 is negative
```

```ents
func f(x: i32) -> i32 {
  let y = x
  y >>= ((30.0:f32 + 9.0:f32) to i32)
  return y
}
```

```errors
shift count 39 is not below the width of i32, 32 bits
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } elif x / ((1.0:f64 - 1.0:f64) to u32) > 1 { k = 2 }
  return k
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } elif x % ((1.0:f64 - 1.0:f64) to u32) > 1 { k = 2 }
  return k
}
```

```ents
func f(c: bool, x: i32) -> u32 {
  let k: u32
  if c { k = 1 } elif (1:i32 / ((0.0:f32 * 3.0:f32) to i32)) > x { k = 2 }
  return k
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  let y = x
  if c { k = 1 } else { y /= ((1.0:f64 - 1.0:f64) to u32) }
  return k + y
}
```

```ents
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } else { return x + ((1.0:f64 - 1.0:f64) to u32) }
  return k
}
```

## A cast that always traps, and what a function that ends in a trap gives back

A float known where the program is compiled that, truncated, is no value of the 32 or 64 bits the integer type is computed in traps where a cast with `to` runs, and nothing is reached past it; one in the right side of `&&` or `||`, or in the value of a branch, ends that side alone. A nested function with no result of its own gives back the variables it writes where it ends, though nothing reaches there. A `break` or `continue` with a condition is an `if` around the branch where deferred calls run first; one call that comes to nothing leaves the plain branch, two do not. An inline function that calls itself as a method is said where the receiver starts. An `if` with a type written on it is one value among the branches of another, and one in parentheses is its branches. A part of a def's value refused where the def is read is not also said to be no constant.

```ents
func e6() -> (r7: i32) {
  r7 = 1
  let v8 = (-2147483648 to f64) to u32
}
```

```ents
func f2(a3: i32) {
  func n6() {
    assert false
    a3 |= 1
  }
}
```

```ents
func f2(a3: i32) -> i32 {
  func n6() -> i32 {
    assert false
    a3 |= 1
  }
  return n6() + a3
}
```

```ents
func f2(a3: i32) -> i32 {
  func n6() {
    a3 |= 1
    assert false
  }
  func n7() {
    a3 |= 1
    return when a3 == 1
    assert false
  }
  n6()
  n7()
  return a3
}
```

```ents
global g2 = 1.0
func f7() -> u64 {
  for i10 in 2 {
    defer sqrt(g2)
    defer sqrt(g2)
    continue when true
  }
  return 1
}
```

```ents
func f7(n: u32) -> u64 {
  for i in n {
    defer abs(1.5)
    break when i == 3
  }
  return 1
}
```

```ents
inline func f2() {
  1.f2()
}
```

```errors
'f2' expected 0 arguments, got 1: the receiver is one
inline 'f2' calls itself: its body would be put in at its own calls without end; declare it without inline
```

```ents
inline func f2(a: u32) -> u32 => a.f2()
```

```errors
inline 'f2' calls itself: its body would be put in at its own calls without end; declare it without inline
```

```ents
func f4() {
  g1 = if true { g1 } else { if true { 1 } else { 0 }:u16 }
}
global g1: i64 = 8
```

```ents
func f4(c: bool, x: u16, y: u16) -> i64 {
  return if c { g1 } else { (if c { x } else { y }) }
}
global g1: i64 = 8
```

```ents
func f4(c: bool, x: u16, y: u16) -> i64 {
  return if c { g1 } else { if c { x } else { y } }
}
global g1: i64 = 8
```

```ents
func f4(c: bool, x: u16, y: u16) -> i64 {
  return if c { g1 } else { if c { x } else { y } as u32 }
}
global g1: i64 = 8
```

```ents
def k1 = -4 | -2147483648
global g2 = 1:i16 + k1
```

```errors
cannot assign int(-2147483648) to i16
```

```ents
def k1 = 100000
global g2 = 1:i16 + k1
```

```errors
cannot assign int(100000) to i16
```

```ents
global g2 = 1:i16 + (4 | 100000)
```

```errors
cannot assign int(100004) to i16
```

```ents
def k1 = -4 | -2147483648
def k2 = 1:i16 + k1
```

```errors
cannot assign int(-2147483648) to i16
```

```ents
func f4(c: bool, x: u16, y: u16) -> i64 {
  return if c { g1 } else { (if c { x } else { y }:u16) }
}
global g1: i64 = 8
```

```ents
func g(x: f64) {}
func f7(n: u32, v: f64) -> u64 {
  for i in n {
    defer g(v)
    break when i == 3
    continue when i == 2
  }
  return 1
}
```

```ents
inline func a(x: u32) -> u32 => x.b()
inline func b(x: u32) -> u32 => 1 + x.a()
```

```errors
inline 'a' calls itself through 'b': its body would be put in at its own calls without end; declare it without inline
```

```ents
func f() -> (r: i32) {
  r = 1
  if 1 > (4294967296.0:f32) to u8 { r = 2 }
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = 1 > (4294967296.0:f32) to u8
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((4294967296.0:f32) to u8) + 1
}
```

```ents
func f() -> (r: i32) {
  r = 1
  while 1 > (4294967296.0:f32) to u8 { r = 2 }
}
```

```ents
func f() -> (r: i32) {
  r = 1
  return 1 when ((4294967296.0:f32) to u8) > 1
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = 1 > 2 || 1 > (4294967296.0:f32) to u8
}
```

```ents
func f() -> (r: i32) {
  r = 1
  r = if 1 > (4294967296.0:f32) to u8 { 1 } else { 2 }
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = max(1, (4294967296.0:f32) to u8)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((-1.0:f32) to u8)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((-0.5:f32) to u8)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((2147483648.0:f32) to i8)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((-2147483648.0:f32) to i8)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((9223372036854775808.0:f64) to i64)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = ((4294967296.0:f64) to i64)
}
```

```ents
func f() -> (r: i32) {
  r = 1
  return 1 when 1 > (16777216.0:f32) to u8
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = if r == 1 { (4294967296.0:f32) to u8 } else { 2 }
}
```

```ents
func f() -> (r: i32) {
  r = 1
  let b = r == 1 && 1 > (4294967296.0:f32) to u8
}
```

```ents
global g2 = 1.0
func f7() -> u64 {
  for i10 in 2 {
    defer sqrt(g2)
    continue when true
  }
  return 1
}
```

```ents
func f7(n: u32) -> u64 {
  for i in n {
    defer abs(1.5)
    defer abs(2.5)
    break when i == 3
  }
  return 1
}
```

```ents
global g2 = 1.0
func f7(n: u32) -> u64 {
  for i in n {
    defer sqrt(g2)
    while true {
      defer sqrt(g2)
      break when i == 3
      continue when i == 2
    }
    break when i == 3
  }
  return 1
}
```

A function declared in a body, whose own body always traps, does not end the body that declares it.

```ents
export func e9() -> (r10: f64) {
  r10 = 1.0
  func n12() -> u8 => (-1.0:f32) to u8
}
test "t" { assert e9() == 1.0 }
```

## The locals of inline calls in a chain of method calls and in an elif chain

An inline function called as a method of the result of another inline call is another call than its receiver: its locals stand after those of its arguments, as those of any call do, and not with the receiver's. The locals made for the parts of an `if` with `elif`s stand in the order the parts are written in: the first test and its branch, the `else`, then each `elif` from the last to the first. A cast that traps in the value of a `return` with a condition ends the path only where the condition holds.

```ents
inline func f4(a5: u64, a6: u32) -> u32 => 1
func f7() -> u32 {
  return f4(1, 1).f4(f4(1, 1))
}
```

```ents
inline func add(a: u32, b: u32) -> u32 {
  let s = a + b
  return s
}
func f(n: u32) -> u32 {
  let x = n.add(1).add(add(n, 2)).add(3)
  return x + add(x, 1).add(4)
}
```

```ents
inline func twice(a: u32) -> u32 => a * 2
func f(n: u32) -> u32 => n.twice().twice() + twice(n).twice()
```

```ents
inline func f7(a8: u64, a9: u32, a10: u16) -> f32 {
  return 1.0
}
func f4(c: bool) -> f32 {
  let v = 1.f7(1, 2)
  return v + 2.f7(3, 4)
}
```

```ents
inline func add(a: u32, b: u32) -> u32 {
  let s = a + b
  return s
}
func f(n: u32) -> u32 {
  defer n.add(1).add(2)
  let x = add(n, 1).add(add(2, n)).add(add(n, 3).add(4))
  if x > 3 { return x }
  let y = x.add(1)
  return y
}
```

```ents
inline func p(a: u32) -> bool => a > 1
inline func q(b: u32) -> u32 => b + 1
func f(n: u32) -> u32 {
  if p(1) {
    q(11)
  } elif p(2) {
    q(22)
  } elif p(3) {
    q(33)
  } else {
    q(44)
  }
  let v = if p(5) { q(55) } elif p(6) { q(66) } elif p(7) { q(77) } else { q(88) }
  return v
}
```

```ents
def k2 = false
inline func f3() {
  let v4: i16 = 1
}
export func e8() -> f32 {
  if k2 || k2 { } elif true {
    f3()
  } else {
    f3()
  }
  return 1024.0
}
```

```ents
inline func f7(a8: u64, a9: u32, a10: u16) -> f32 {
  return 1.0
}
func f4(g2: bool, c: bool) -> f32 {
  let v20 = if c { 2.0 } elif !g2 { 1.f7(1, 2) } else { 1.f7(0x8, 5) }
  return v20
}
```

```ents
func f(a: i8, b: i8, c: i8, n: u32) -> i8 {
  if n == 1 {
    return a / b
  } elif n == 2 {
    return min(b, c) / max(a, c)
  } elif n == 3 {
    return abs(c) % b
  }
  return if n == 4 { a % c } elif n == 5 { max(a, b) / c } elif n == 6 { b / abs(a) } else { c / b }
}
```

```ents
inline func q(b: u32) -> u32 => b + 1
func f(n: u32) -> u32 {
  if n == 1 {
    q(1)
  } elif n == 2 {
    q(2)
  }
  if n == 3 { q(3) } else { q(4) }
  return 1
}
```

```ents
def k1 = true
func f11() -> (r16: u32) {
  r16 = 2
  return (-1024.0:f32) to u16 when k1
}
```

```ents
func e12(v15: bool) -> (r13: u64) {
  r13 = 1
  return (-1024.0:f64) to u64 when v15
}
```

```ents
func e12(v15: bool) -> (r13: u64) {
  r13 = 1
  return 1 when ((-1024.0:f64) to u64) > 1
}
```

```ents
func e12(v15: bool) -> u64 {
  if v15 { return (-1024.0:f64) to u64 }
  return 2
}
```

Branches that agree on no type are each named, a literal too, where the first of them is.

```ents
func f(a: bool, b: bool, x: u8) -> u32 => if a { x as i16 } elif b { x as u32 } else { 0 }
```

```errors
branches have different types: i16, int(0) and u32 (write a cast, as in x as T)
```

```ents
func f(a: bool, b: bool, x: u8) -> u32 => if a { 1 } elif b { 2 } elif a { x as i16 } else { x as u32 }
func g(a: bool, b: bool, x: u8) -> u32 => if a { 1 } elif b { 1 } elif a { x as i16 } else { x as u32 }
func h(a: bool, b: bool, x: u8) -> u32 => if a { x as i16 } elif b { x as u32 } else { if a { 0 } else { 5 } }
```

```errors
branches have different types: i16, int(1), int(2) and u32 (write a cast, as in x as T)
branches have different types: i16, int(1) and u32 (write a cast, as in x as T)
branches have different types: i16, int(0), int(5) and u32 (write a cast, as in x as T)
```

The sign before the name of a def of a written number is the number's, so `-n` with an `n` of 128 is the -128 that an `i8` holds. One that is computed, or in parentheses, is computed with: 128 is no `i8`.

```ents
def n = 128
def m = n
def tenth = 0.1
data a: []i8 = [-n, 1]
global g: i8 = -m
func f() -> i8 => -n
func h(x: i8) -> bool => x == -n
func t() -> f32 => -tenth
test "the least" { assert f() == -128 && g == -128 && a[0] == -128 && h(-128) && t() == -0.1 }
```

```ents
def sum = 64 + 64
def held = (128)
func f() -> i8 => -sum
func g() -> i8 => -held
func h() -> i8 => -(128)
def few = -3
func k() -> f32 => -few
```

```errors
cannot assign int(128) to i8
cannot assign int(128) to i8
cannot assign int(128) to i8
integer literal at f32: write 3.0
```

A number of 64 bits cut to a narrow type and widened again is cut once: by the mask that is written, where that leaves a number of the type, else by one of the type.

```ents
func mask(y: i64) -> u64 => (y & 255) to u8
func less(y: u64) -> i64 => (y & 7) to u8
func cut(y: u64) -> u64 => (y & 511) to u8
func signed(y: i64) -> i64 => (y & 255) to i8
func ranged(y: u64#200) -> u64 => y to u8
test "the low bits" {
  assert mask(-1) == 255 && less(15) == 7 && cut(511) == 255 && signed(255) == -1 && ranged(199) == 199
}
```

## A bool as a number

A bool is 0 or 1 in its register, an unsigned integer of one bit: given an integer type, signed or not, it is that number as it stands, and no type cuts it. So is an unsigned integer given a signed type that is wider, while one given a signed type of its own width is cut. A constant bool converted to a float is one constant, as a constant number is, in a function, in a global's value and in a def (#896).

```ents
export func b8(b: bool) -> i8 => b as i8
export func b16(b: bool) -> i16 => b to i16
export func below(b: bool, w: i8) -> bool => (b to i8) < w
export func most(b: bool) -> i8 => max(7:i8, b as i8)
export func wide(b: bool) -> i64 => (b to i8) to i64
export func wider(v: u8) -> i16 => v to i16
export func same(v: u8) -> i8 => v as i8
```

An operator reads it as that number too: what `&`, `|` and `^` give of an `i8` that a bool was given and another `i8` is an `i8` as it stands. The released compiler extends it there, as it takes a bool for any byte where it looks at an operator (#896); the results are the same.

```ents
export func low(b: bool, c: i8) -> i8 => 100 % (b to i8 | c)
export func less(b: bool) -> bool => (b to i8 ^ 1) < 1
export func wide(b: bool) -> i32 => (b to i8 & 1) to i32
test "a bool as an i8 among operators" {
  assert low(true, -2) == 0 && low(false, 7) == 2
  assert less(true) && !less(false)
  assert wide(true) == 1 && wide(false) == 0
}
```

```ents
def on = true
global lit: f32 = true to f32
global sum: f64 = (false to f64) + 1.0
export func both() -> f32 => (true & true) to f32
export func named() -> f64 => on to f64
export func held() -> f64 => lit to f64 + sum
export func least() -> f64 => min(true to f64, 2.0)
test "a constant bool as a float" {
  assert both() == 1.0 && named() == 1.0 && held() == 2.0 && least() == 1.0
}
```

```ents
export func sum() -> f32 => (true to f32) + 1.0
export func size() -> f64 => abs(false to f64)
```

## A narrow value rotated

A `u8`, `i8`, `u16` or `i16` is rotated in its own width: its bits stand side by side through the register, which is rotated as a word (4.5). What it is cut off to is done where its high bits are read.

```ents
func left(b: u8, n: u32) -> u8 => b <<< n
func right(b: u8, n: u32) -> u8 => b >>> n
func signed(b: i8, n: u32) -> i8 => b >>> n
func wide(b: u16, n: u8) -> u32 => b >>> n
func sum(b: i16, n: u8) -> i16 => (b + 1) >>> n
func long(b: i16, n: u64) -> i16 => b <<< n
func above(b: u8, n: u8) -> bool => b >>> n > 5
func some(b: u8#16) -> u8 => b <<< 4
func twice(b: u8, n: u32) -> u8 => b >>> n >>> n
func grown(b: u8, n: u32) -> u64 => (b >>> n) to u64
test "in the width of the type" {
  assert left(0x81, 1) == 3 && left(0x81, 9) == 3 && left(0x12, 4) == 0x21
  assert right(1, 1) == 0x80 && right(0x81, 8) == 0x81
  assert signed(1, 1) == -128 && signed(-128, 7) == 1 && signed(-2, 1) == 127
  assert wide(0x1234, 4) == 0x4123 && wide(1, 17) == 0x8000
  assert sum(0, 1) == -32768 && sum(-1, 5) == 0
  assert long(0x4001, 1) == -32766 && long(3, 65) == 6
  assert !above(5, 0) && above(1, 1) && !above(0x20, 5)
  assert some(15) == 0xf0 && twice(0x12, 2) == 0x21 && grown(1, 1) == 128
}
```

A constant is rotated so too, and an assignment rotates a place.

```ents
data t = [10:u8, 20, 30, 40]
func pick(b: u8, n: u32) -> u8 => t[(b >>> n) & 3]
func kept(b: u8, n: u32) -> u8 { b >>>= n  b <<<= 1  return b }
func at(p: *mut u8, n: u32) { p.* = p.* >>> n }
data cell = mut 0x81:u8
func one() -> u8 => 1:u8 <<< 7
func low() -> i8 => -127:i8 <<< 1:u32
test "constants and places" {
  assert pick(0x20, 5) == 20 && kept(1, 1) == 1
  at(cell, 4)
  assert cell.* == 0x18
  assert one() == 128 && low() == 3
}
```

```ents
func a(b: bool) -> bool => b <<< 1
func b(b: u8, n: f32) -> u8 => b <<< n
func c(b: u8) -> u8 => b <<< -1
func d(b: u8) -> u8 => b <<< 8
```

```errors
'<<<' cannot be applied to bool: cast it to an integer first
'<<<' needs integer operands, not f32
shift count -1 is negative
shift count 8 is not below the width of u8, 8 bits
```

<!-- spec:end -->
