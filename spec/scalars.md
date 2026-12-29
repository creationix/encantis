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

<!-- spec:end -->
