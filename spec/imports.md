# Imports from the host

What `import "env" (...)` takes from the host, and what a module may do with it ([Host imports](../docs/encantis.md#host-imports)). What is checked of a value that comes in with a call is in [The host's edge](host.md). The page is one compile region.

<!-- spec:begin compile -->

## The import section

Functions and globals are imported in the order they are written, wherever the import stands in the module, and used or not. A value of several registers is an import for each: a global named after its part, a parameter or a result one after another. A global is immutable. The module's own come after.

```ents
import "env" (
  "size" global size: (w: i32, h: f32)
  "tick" func()
  "now" func now() -> f64
)
global mine: u32 = 3
export func f() -> f64 => now()
import "other" "put" func put(s: []u8, k: u8) -> (a: u8, b: i64)
```

```wat same-wasm
(module
  (import "env" "size_w" (global i32))
  (import "env" "size_h" (global f32))
  (import "env" "tick" (func))
  (import "env" "now" (func $now (result f64)))
  (import "other" "put" (func (param i32 i32 i32) (result i32 i64)))
  (global (mut i32) (i32.const 3))
  (func (export "f") (result f64) (call $now)))
```

One of the host's names can be imported more than once, for other types or under other names, and one of the module's names can be imported from two places. The text after the import's name is the host's, whatever it holds:

```ents
import "env" "log" func log(x: u32)
import "env" "log" func log_wide(x: i64)
import "" "two words" func shout()
import "console" "a.b%c$d(e)" func()
export func f() { log(1)  log_wide(2)  shout() }
```

```wat same-wasm
(module
  (import "env" "log" (func $log (param i32)))
  (import "env" "log" (func $log_wide (param i64)))
  (import "" "two words" (func $shout))
  (import "console" "a.b%c$d(e)" (func))
  (func (export "f")
    (call $log (i32.const 1))
    (call $log_wide (i64.const 2))
    (call $shout)))
```

## A function of the host is a function

It is called by its name or as a method, from an inline body too, and its value can be let go. The compiler knows nothing of what it does, so each call is made.

```ents
import "env" "rand" func rand(below: u32) -> u32
inline func die(sides: u32) -> u32 => rand(sides) + 1
export func roll() -> u32 => die(6) + 20.rand()
export func skip() { rand(1)  rand(1) }
```

```wat same-wasm
(module
  (import "env" "rand" (func $rand (param i32) (result i32)))
  (func (export "roll") (result i32) (local i32)
    (local.set 0 (i32.const 6))
    (i32.add
      (i32.add (call $rand (local.get 0)) (i32.const 1))
      (call $rand (i32.const 20))))
  (func (export "skip")
    (drop (call $rand (i32.const 1)))
    (drop (call $rand (i32.const 1)))))
```

Its arguments meet the parameters' types as those of any function, and no value is the function:

```ents
import "env" "f" func f(x: u8) -> u8
func g() -> u8 { f()  f(1, 2)  return f(300) }
func h() { let k = f }
```

```errors
'f' expected 1 argument, got 0
'f' expected 1 argument, got 2
argument 1: cannot assign int(300) to u8
'f' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

Its call is no constant:

```ents
import "env" "f" func f(x: u8) -> u8
def k = f(3)
global g: u8 = f(3)
data d = [f(3)]
```

```errors
def value must be a compile-time constant
global initializer must be a compile-time constant
data 'd' is laid out at compile time: its values must be constants
```

## A global of the host is read

Its value is the host's, given once. It is in no initial value, no data and no length, and nothing assigns to it or to a part of it. What an address in it points to is memory like any other.

```ents
import "env" "w" global w: (a: u32, b: *mut [4]u8)
export func f() -> u32 { w.b[1] = 3  w.b.* = [1, 2, 3, 4]  return w.a + w.b[1] as u32 }
```

```ents
import "env" "w" global w: (a: u32, b: u8)
func f() { w = (1, 2)  w.a = 3  w.a += 3  (w, _) = (w, 4) }
```

```errors
cannot assign to 'w': a global imported from the host is read-only (its value is the host's, given once)
cannot assign to 'w': a global imported from the host is read-only (its value is the host's, given once)
cannot assign to 'w': a global imported from the host is read-only (its value is the host's, given once)
cannot assign to 'w': a global imported from the host is read-only (its value is the host's, given once)
```

So is an element that is named by its place, of a tuple too:

```ents known-bug=#982
import "env" "g" global g: (i32, i32)
func f() { g.0 = 1 }
```

```errors
cannot assign to 'g': a global imported from the host is read-only (its value is the host's, given once)
```

```ents known-bug=#982
import "env" "g" global g: (i32, i32)
func f() { g.0 += 1 }
```

```errors
cannot assign to 'g': a global imported from the host is read-only (its value is the host's, given once)
```

```ents known-bug=#982
import "env" "g" global g: (x: i32, y: (i32, i32))
func f() { g.y.1 = 1 }
```

```errors
cannot assign to 'g': a global imported from the host is read-only (its value is the host's, given once)
```

```ents
import "env" (
  "g" global g: (x: i32, y: (i32, i32))
  "h" global h: [2]i32
)
func f() { g.x = 1 }
func k() { h[0] = 1 }
```

```errors
cannot assign to 'g': a global imported from the host is read-only (its value is the host's, given once)
cannot assign to 'h': a global imported from the host is read-only (its value is the host's, given once)
```

```ents
import "env" "w" global w: u32
data t = [1, 2, 3, w]
def q = w + 1
global g: u32 = w
func f(x: [w]u8) -> u32 => 3
```

```errors
data 't' is laid out at compile time: its values must be constants
def value must be a compile-time constant
global initializer must be a compile-time constant
array length must be a compile-time constant
```

What it holds may be any number of its type, so an index by it is one to test. A range that the import writes is the host's word, and is taken:

```ents
import "env" "start" global start: u32#6
import "env" "pick" func pick() -> u32#6
data faces = [1:u8, 2, 3, 4, 5, 6]
export func f() -> u8 => faces[pick()] + faces[start]
```

```ents
import "env" "start" global start: u32
data faces = [1:u8, 2, 3, 4, 5, 6]
export func f() -> u8 => faces[start]
```

```errors
runtime index on *[6]u8 requires 'if let' or '??'
```

## A name is imported once

A name that is taken is said at the import, and an import's name is taken for what comes after it.

```ents
import "env" "f" func f(x: u32)
import "env" "g" func f(x: u8)
import "env" "x" global f: u8
global f: u8 = 3
func f() { }
import "env" "min" func min(a: u32) -> u32
import "env" "F" func f32()
```

```errors
'f' is already declared (first declared at 1:23)
'f' is already declared
'f' is already declared
'f' is already declared (first declared at 1:23)
'f32' is a primitive type's name: a function cannot take it
```

```ents
import "env" "w" func w(x: u32)
import "env" "g" global g: u32
export func f() {
  func w(y: u32) -> u32 => y
  func g(y: u32) -> u32 => y
}
```

```errors
'w' is already declared: a nested function cannot reuse the name of an import (first declared at 1:23)
'g' is already declared: a nested function cannot reuse the name of an import (first declared at 2:25)
```

A type's name is taken in the same way, whatever the host cannot give:

```ents
type Size = u32
import "env" "Size" type Size = u8
enum Shape { Dot }
import "env" (
  "Shape" func Shape(comptime T: type) -> type
  "Dot" func Dot(comptime T: type) -> type
)
```

```errors
'Size' is already declared (first declared at 1:6)
'Shape' is already declared (first declared at 3:6)
'Dot' is already declared (first declared at 3:14)
```

Each parameter of a signature has a name of its own, and so has each result, though no body reads the names of an import's:

```ents known-bug=#979
import "env" "x" func x(a: u8, b: u8, a: u16)
```

```errors
parameter 'a' is declared twice
```

```ents known-bug=#979
import "env" ("x" func x(a: u8) -> (q: u8, r: u8, q: u8)  "y" func(b: u8, b: u8) -> (b: u8, b: u8))
```

```errors
result 'q' is declared twice
parameter 'b' is declared twice
result 'b' is declared twice
```

## What the host has none of

The host has functions and globals. It knows no type, no def, and no parameter that is filled in before the program runs.

```ents
type Q = (a: u8)
import "env" (
  "size" type Size = (w: i32, h: i32)
  "q" type R = Q
  "id" type Id = brand u32
  "e" type E = extern (a: u8, b: u32)
  "x" def x
  "g" func g(comptime n: u32) -> u32
)
func f(s: Size, b: Id) -> u32 => x + s.w as u32 + b.u32
```

```errors
a type is imported from a source module, and 'env' is the host's: declare it here, type Size = (w: i32, h: i32)
a type is imported from a source module, and 'env' is the host's: declare it here, type R = Q
a brand is imported from a source module, and 'env' is the host's: the host knows no brand
a type is imported from a source module, and 'env' is the host's: declare it here, type E = extern (a: u8, b: u32)
a host import cannot be a def: its value is known only to the host, so import a global
a host import cannot have comptime parameters
```

## An address of the host's

An address that the host gives is one in the module's memory, whose first page holds null. An import that has an address in it makes no memory by itself, and a comparison with none reads none. The memory is there where something is read or written, and where a call's result is checked to lie in it.

```ents
import "env" "p" global p: ?*u8
import "env" "f" func f(s: []u8)
export func g() -> bool => p == none
```

```wat same-wasm
(module
  (import "env" "p" (global $p i32))
  (import "env" "f" (func (param i32 i32)))
  (func (export "g") (result i32) (i32.eqz (global.get $p))))
```

```ents
import "env" "f" func f() -> *u16
export func g() { f() }
```

```wat same-wasm
(module
  (import "env" "f" (func $host (result i32)))
  (memory 1)
  (func $f (result i32) (local i32)
    (if (i32.or
          (i32.eqz (local.tee 0 (call $host)))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.const 2))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (local.get 0))
  (func (export "g") (drop (call $f))))
```

A memory that is declared to have no page holds no address, so a module whose code has one cannot have it:

```ents
import "env" "f" func f(x: ?*u8)
memory 0
export func g() { f(none) }
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

## An import in a test

A test imports what it alone uses. Its names are new there, and are known to the end of the test.

```ents
import "env" "w" func w(x: u32)
global g: u32 = 1
test "a" {
  import "env" "a" func w(y: u32) -> u32
  import "env" "b" global g: u32
  import "env" "c" func z() -> u32
  import "env" "d" func z() -> u32
  import "env" "e" type T = u32
  import "env" "f" def d
}
func f() -> u32 => z()
```

```errors
'w' is already declared: an import in a test cannot reuse the name of an import (first declared at 1:23)
'g' is already declared: an import in a test cannot reuse the name of a global (first declared at 2:8)
'z' is already declared
a test imports no type: import e at the top of the module
a host import cannot be a def: its value is known only to the host, so import a global
unknown identifier 'z'
```

<!-- spec:end -->
