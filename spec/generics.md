# Generics

Generic functions: a function with a compile-time type parameter, compiled once for each type it is used with. Generic types, a type with type parameters, comptime function parameters, method calls and the calls a generic's body makes have their own sections at the end. The rules are the "Generics" chapter of [`docs/encantis.md`](../docs/encantis.md), whose own examples are run as tests too. This file holds the cases that are too detailed for the reference: how the new forms parse, programs at the edges of what is accepted, and one case for every error.

The accepted modules of this file are also compiled and validated (see [`README.md`](README.md)), so nothing is listed here as accepted that does not build.

<!-- spec:begin compile -->

## Declarations

A parameter marked `comptime` is a field with `comptime` set. The type of a type parameter is the keyword `type`. Ordinary parameters have no `comptime` key at all.

```ents FuncDecl
func max(comptime T: type, a: T, b: T) -> T => a
```

```json ast
{
  "kind": "FuncDecl",
  "ident": "max",
  "signature": {
    "kind": "FuncSignature",
    "input": {
      "kind": "CompositeType",
      "fields": [
        {
          "kind": "Field",
          "comptime": true,
          "ident": "T",
          "type": {
            "kind": "TypeType"
          }
        },
        {
          "kind": "Field",
          "ident": "a",
          "type": {
            "kind": "TypeRef",
            "name": "T"
          }
        },
        {
          "kind": "Field",
          "ident": "b",
          "type": {
            "kind": "TypeRef",
            "name": "T"
          }
        }
      ]
    },
    "output": {
      "kind": "TypeRef",
      "name": "T"
    }
  },
  "body": {
    "kind": "ArrowBody",
    "expr": {
      "kind": "IdentExpr",
      "name": "a"
    }
  }
}
```

`comptime` belongs to parameter lists. A struct type is a list of fields:

```ents
type P = (comptime T: type, x: T)
```

```errors
Expected
```

So is a result:

```ents
func f(a: u32) -> (comptime T: type) => a
```

```errors
Expected
```

`type` is not a type on its own:

```ents
func f(t: type) -> u32 => 0
```

```errors
Expected
```

`comptime` is a reserved word:

```ents
func comptime(a: i32) -> i32 => a
```

```errors
'comptime' is a keyword: choose another name
```

## Type arguments

A call argument that could not start an expression is parsed as a type. A bare type name can (it is also how a unit variant is written), so it is a name, which the checker reads as a type where a type is wanted:

```ents Expr
first(Pt, ps)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "Pt"
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "ps"
      }
    }
  ]
}
```

A slice type:

```ents Expr
first([]u8, ps)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "TypeExpr",
        "type": {
          "kind": "IndexedType",
          "element": {
            "kind": "PrimitiveType",
            "name": "u8"
          },
          "size": null,
          "specifiers": []
        }
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "ps"
      }
    }
  ]
}
```

A pointer type:

```ents Expr
first(*mut Pt, ps)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "TypeExpr",
        "type": {
          "kind": "PointerType",
          "pointee": {
            "kind": "TypeRef",
            "name": "Pt"
          },
          "mutable": true
        }
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "ps"
      }
    }
  ]
}
```

A ranged integer:

```ents Expr
first(u8#16, ps)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "TypeExpr",
        "type": {
          "kind": "PrimitiveType",
          "name": "u8",
          "max": "16"
        }
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "ps"
      }
    }
  ]
}
```

A function type:

```ents Expr
apply((u32) -> u32, f)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "apply"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "TypeExpr",
        "type": {
          "kind": "FuncType",
          "input": {
            "kind": "CompositeType",
            "fields": [
              {
                "kind": "Field",
                "ident": null,
                "type": {
                  "kind": "PrimitiveType",
                  "name": "u32"
                }
              }
            ]
          },
          "output": {
            "kind": "PrimitiveType",
            "name": "u32"
          }
        }
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "f"
      }
    }
  ]
}
```

A type that is also an expression stays an expression, and the checker reads it as a type where the parameter is one. A primitive is an identifier:

```ents Expr
max(u32, a, b)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "max"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "u32"
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "a"
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "b"
      }
    }
  ]
}
```

A tuple type is a tuple:

```ents Expr
first((i32, i32), ps)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "TupleExpr",
        "elements": [
          {
            "kind": "Arg",
            "name": null,
            "value": {
              "kind": "IdentExpr",
              "name": "i32"
            }
          },
          {
            "kind": "Arg",
            "name": null,
            "value": {
              "kind": "IdentExpr",
              "name": "i32"
            }
          }
        ]
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "ps"
      }
    }
  ]
}
```

Array literals are still array literals, also the ones that look like the start of an array type:

```ents Expr
f([], x)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "f"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "ArrayExpr",
        "elements": []
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "x"
      }
    }
  ]
}
```

```ents Expr
f([4], x)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "f"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "ArrayExpr",
        "elements": [
          {
            "kind": "LiteralExpr",
            "value": {
              "kind": "int",
              "value": "4",
              "radix": 10
            }
          }
        ]
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "x"
      }
    }
  ]
}
```

## Accepted

Both arithmetic classes include `ord` and allow `+`, `-`, `*`, `/`, unary `-`, `abs`, `min` and `max`.

```ents
func bounded(comptime T: ord, x: T, limit: T) -> T => if x < limit { x } else { limit }
func capped_sum(comptime T: int, x: T, y: T) -> T {
  let limit: T = 127
  return bounded(x + y, limit)
}
func clamp(comptime T: float, x: T, limit: T) -> T => max(-limit, min(x, limit))
func mean_error(comptime T: float, x: T, y: T) -> T {
  let total: T = 0.0
  total += abs(x)
  total += abs(y)
  return total / 2.0
}

test "arithmetic in each class" {
  assert capped_sum(i8, 3, 5) == 8
  assert capped_sum(u64, 200, 2) == 127
  assert clamp(f32, -3.0, 2.0) == -2.0
  assert bounded(mean_error(f64, -2.0, 6.0), 5.0) == 4.0
}
```

A type parameter may stand anywhere in the parameter list. Written out, its argument stands in the same place.

```ents
func at(xs: []T, comptime T: type, i: u32) -> T => xs.ptr[i]

export func a(xs: []u16) -> u16 => at(xs, 2)
export func b(xs: []u8) -> u8 => at(xs, u8, 2)
```

Arguments for one type parameter agree in either order. Literals alone give their default. A return type has no say.

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, a: T) -> T => a + a
func has(comptime T: eq, xs: []T, x: T) -> bool => xs.len > 0

export func mixed(a: u8, b: u32) -> u32 => larger(a, b)
export func signed(a: u8, b: i8) -> i16 => larger(b as i16, a)
export func real(a: u8, y: f32) -> f32 => larger(a to f32, y)
export func method(a: u8, b: u32) -> u32 => a.larger(b)
export func plain() -> i32 => larger(1, 2)
export func float() -> f64 => larger(1.0, 2.5)
export func wraps(a: u8) -> u32 => twice(a)
export func held(xs: []u64, a: u8) -> bool => has(xs, a)

test "the arguments for a type parameter agree" {
  assert mixed(200, 100000) == 100000 && method(200, 100000) == 100000
  assert signed(200, -1) == 200
  assert real(3, 2.5) == 3.0
  assert plain() == 2 && float() == 2.5
  assert wraps(200) == 144
}
```

```ents same-wasm
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, a: T) -> T => a + a
func has(comptime T: eq, xs: []T, x: T) -> bool => xs.len > 0

export func mixed(a: u8, b: u32) -> u32 => larger(u32, a, b)
export func signed(a: u8, b: i8) -> i16 => larger(i16, b as i16, a)
export func real(a: u8, y: f32) -> f32 => larger(f32, a to f32, y)
export func method(a: u8, b: u32) -> u32 => larger(u32, a, b)
export func plain() -> i32 => larger(i32, 1, 2)
export func float() -> f64 => larger(f64, 1.0, 2.5)
export func wraps(a: u8) -> u32 => twice(u8, a)
export func held(xs: []u64, a: u8) -> bool => has(u64, xs, a)
```

A tuple decides by its typed parts: here `i` decides `T` wherever it stands, also in a tuple inside the tuple, and the literals take the type `T` turns out to be. The literals by themselves decide nothing (see the errors below).

```ents
func keep(comptime T: type, p: (T, T)) -> T => p.0
func deep(comptime T: type, p: ((T, u8), T)) -> T => p.1

export func a(i: u32) -> u32 => keep((i, 1)) + keep((2, i))
export func b(i: u16) -> u16 => deep(((1, 2), i)) + deep(((i, 2), 3))
```

```ents same-wasm
func keep(comptime T: type, p: (T, T)) -> T => p.0
func deep(comptime T: type, p: ((T, u8), T)) -> T => p.1

export func a(i: u32) -> u32 => keep(u32, (i, 1)) + keep(u32, (2, i))
export func b(i: u16) -> u16 => deep(u16, ((1, 2), i)) + deep(u16, ((i, 2), 3))
```

A struct type with named fields is written in place as a type argument as it is after a colon, also where its field types are not expressions (`[]u8`, `Pt`, `?*Pt`) and where it has one field. It is the type a `type` of it names, and compiles to the same module.

```ents
type Pt = (q: i32, r: i32)
func size(comptime T: type) -> u32 => sizeof(T)
func pick(comptime T: type, first: bool, a: T, b: T) -> T => if first { a } else { b }

export func f() -> u32 => size((at: Pt, n: u8)) + size((at: Pt)) + size((p: ?*Pt))
export func g(c: bool, s: []u8, p: Pt) -> i32 => pick((name: []u8, at: Pt), c, (name: s, at: p), (name: "b", at: p)).at.r
```

```ents same-wasm
type Pt = (q: i32, r: i32)
type Two = (at: Pt, n: u8)
type One = (at: Pt)
type Ref = (p: ?*Pt)
type Named = (name: []u8, at: Pt)
func size(comptime T: type) -> u32 => sizeof(T)
func pick(comptime T: type, first: bool, a: T, b: T) -> T => if first { a } else { b }

export func f() -> u32 => size(Two) + size(One) + size(Ref)
export func g(c: bool, s: []u8, p: Pt) -> i32 => pick(Named, c, (name: s, at: p), (name: "b", at: p)).at.r
```

A struct literal is an untyped literal: it takes the type the parameter turns out to have.

```ents
type Pt = (q: i32, r: i32)
func pick(comptime T: type, first: bool, a: T, b: T) -> T => if first { a } else { b }

export func a(c: bool, p: Pt) -> Pt => pick(c, p, (q: 0, r: 0))
export func b(c: bool) -> Pt => pick(Pt, c, (1, 2), (q: 3, r: 4))
```

A generic used only by a test.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

test "max" {
  assert max(i64, -1, 5) == 5
}
```

A generic with a broken body that nobody calls: its body is checked all the same, where it is declared.

```ents
func unused(comptime T: type, x: T) -> T => nothing(x)

export func f() -> u32 => 1
```

```errors
unknown identifier 'nothing'
```

A local named like a primitive does not change what a type argument means.

```ents
func head(comptime T: type, xs: []T) -> T => xs.ptr[0]

export func f(xs: []u8) -> u8 {
  let u8: u8 = 3
  return head(u8, xs) + u8
}
```

An array of arrays works the same in a generic. Matched against `*[2][3]i32`, `*[2][3]T` binds `T` to `i32`, `*[2]R` binds `R` to `[3]i32`, and `*[2][k]T` binds `k` to 3 and `T` to `i32`; either way the parameter points at two rows of three in place, and the instance is the function written out for it.

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data board: *mut [2][3]u8 = mut [[0; 3]; 2]

func cell(comptime T: type, m: *[2][3]T, i: u32#2, j: u32#3) -> T => m[i][j]
func put(comptime T: type, m: *mut [2][3]T, i: u32#2, j: u32#3, v: T) {
  m[i][j] = v
}
func row(comptime R: type, m: *[2]R, i: u32) -> *R => if let r = &m[i] { r } else { &m[0] }
func cells(comptime k: u32, comptime T: type, m: *[2][k]T) -> u32 {
  let n: u32 = 0
  for r in m {
    n += r.len
  }
  return n * sizeof([k]T)
}

export func a(i: u32#2, j: u32#3) -> i32 => cell(i32, grid, i, j)
export func b(i: u32#2, j: u32#3, v: u8) {
  put(board, i, j, v)
}
export func c(i: u32) -> *[3]i32 => row(grid, i)
export func d() -> u32 => cells(grid)

test "an array of arrays in a generic" {
  b(1, 2, 9)
  assert board[1][2] == 9
  assert a(1, 2) == 5
  assert c(1)[0] == 3
  assert c(7) == &grid[0]
  assert d() == 72
}
```

```ents same-wasm
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data board: *mut [2][3]u8 = mut [[0; 3]; 2]

func cell_i32(m: *[2][3]i32, i: u32#2, j: u32#3) -> i32 => m[i][j]
func put_u8(m: *mut [2][3]u8, i: u32#2, j: u32#3, v: u8) {
  m[i][j] = v
}
func row_i32x3(m: *[2][3]i32, i: u32) -> *[3]i32 => if let r = &m[i] { r } else { &m[0] }
func cells_i32x3(m: *[2][3]i32) -> u32 {
  let n: u32 = 0
  for r in m {
    n += r.len
  }
  return n * sizeof([3]i32)
}

export func a(i: u32#2, j: u32#3) -> i32 => cell_i32(grid, i, j)
export func b(i: u32#2, j: u32#3, v: u8) {
  put_u8(board, i, j, v)
}
export func c(i: u32) -> *[3]i32 => row_i32x3(grid, i)
export func d() -> u32 => cells_i32x3(grid)
```

So does a slice of rows: `[][2]T` with `T = i32` is a `[][2]i32`, whose elements are rows of two in place.

```ents
data rows: [][2]i32 = [[7, 1], [3, 4], [5, 6]]

func at(comptime T: int, s: [][2]T, i: u32, j: u32#2) -> T => if let r = &s[i] { r[j] } else { 0 }
func sum(comptime T: int, s: [][2]T) -> T {
  let t: T = 0
  for r in s {
    t += r[0] * r[1]
  }
  return t
}

export func e(i: u32, j: u32#2) -> i32 => at(rows, i, j)
export func f() -> i32 => sum(rows)

test "a slice of rows in a generic" {
  assert e(2, 1) == 6
  assert e(3, 0) == 0
  assert f() == 49
}
```

```ents same-wasm
data rows: [][2]i32 = [[7, 1], [3, 4], [5, 6]]

func at_i32(s: [][2]i32, i: u32, j: u32#2) -> i32 => if let r = &s[i] { r[j] } else { 0 }
func sum_i32x2(s: [][2]i32) -> i32 {
  let t: i32 = 0
  for r in s {
    t += r[0] * r[1]
  }
  return t
}

export func e(i: u32, j: u32#2) -> i32 => at_i32(rows, i, j)
export func f() -> i32 => sum_i32x2(rows)
```

A string with no type to meet is laid out at the end of the function it is in, in an instance as in the same function written by hand.

```ents
data other = "zz"
func tag(comptime T: type, x: T) -> u8 {
  let s = "ab"
  let t = "cd"
  return t[1] - s[0]
}
export func f() -> u8 => tag(u8, 1) + tag(u32, 2)
export func g() -> []u8 => "tail"

test "strings in a generic" {
  assert f() == 6
}
```

```ents same-wasm
data other = "zz"
func tag_u32(x: u32) -> u8 {
  let s = "ab"
  let t = "cd"
  return t[1] - s[0]
}
func tag_u8(x: u8) -> u8 {
  let s = "ab"
  let t = "cd"
  return t[1] - s[0]
}
export func f() -> u8 => tag_u8(1) + tag_u32(2)
export func g() -> []u8 => "tail"
```

An exported generic. Nothing is exported to the host for it.

```ents
export func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
```

The bit counts are `int`'s too: every type in it is at most 64 bits, and an instance counts as the type it is given does.

```ents
func bits(comptime T: int, x: T) -> u8 => popcnt(x)
func lead(comptime T: int, x: T) -> u8 => clz(x)

test "bit counts of a type parameter" {
  assert bits(0xF0:u8) == 4
  assert bits(-1:i64) == 64
  assert lead(1:u32) == 31
  assert lead(1:u8) == 31
}
```

```ents
func bits(comptime T: float, x: T) -> u8 => popcnt(x)
```

```errors
popcnt needs T to be int
```

An address is a 32-bit word. Both conversions work for every integer in the class.

```ents
func addr(comptime T: int, p: *u8) -> T => p as T
func convert(comptime T: int, p: *u8) -> T => p to T

test "an address keeps its low bits or widens unsigned" {
  let p = (0x800000ff:u32) as *u8
  assert addr(i8, p) == -1
  assert addr(i64, p) == 0x800000ff
  assert convert(u8, p) == 255
  assert convert(u64, p) == 0x800000ff
}
```

Each number class accepts its own zero.

```ents
func whole(comptime T: int) -> T { let s: T = 0 return s }
func real(comptime T: float) -> T { let s: T = 0.0 return s }

test "zero of each kind" {
  assert whole(u8) == 0
  assert real(f32) == 0.0
}
```

Memory of a type parameter's values is viewed where every type of its class lies in memory, with the lengths left to each instance. `int` and `float` are numbers whose every bit pattern is a value, so memory is viewed as them too, and written through a view.

```ents
func byte(comptime T: int, p: *[4]T) -> u8 => p.u8[15]
func top(comptime T: int, p: *[4]T) -> u8 => view(u8, p)[15]
func read(comptime T: float, p: *[16]u8) -> T => view(T, p)[1]
func clear(comptime T: int, p: *mut T) { p.u8[..] = 0 }
func first(comptime T: eq, xs: []T) -> u8 => xs.u8[0] ?? 0

export func a(p: *[4]u32) -> u8 => byte(p) + top(p)
export func b(p: *[16]u8) -> f64 => read(f64, p)
export func c(p: *mut u16) { clear(p) }
export func d(xs: []bool) -> u8 => first(xs)
```

A literal behind an address says no type by itself: it is a member of the set its type parameter gets its type from, as a value given for it is.

```ents
func second(comptime T: type, p: *T, x: T) -> T => x
func last(comptime T: type, s: []T, x: T) -> T => s[s.len - 1] ?? x
func same(comptime T: type, p: T, q: T) -> T => p

func a() -> i64 => second(&1, 2:i64)
func b(x: i64) -> i64 => last(&[1, 2, 3], x)
func c(x: i64) -> i64 => last(&[1, 2:u8, 3], x)
func d(p: bool) -> i64 => second(if p { &1 } else { &2 }, 4:i64)
func e() -> i64 => last(&[(1, 2), (3, 4)], (5:i64, 6)).1
func f(x: f32) -> f32 => last(&[&[1.5], &[2.5, x]], &[3.5])[1] ?? 0.0
func g(p: bool) -> i64 => same(if p { &1 } else { &2 }, &(3:i64)).*

test "literals behind an address" {
  assert a() == 2 && b(9) == 3 && c(9) == 3
  assert d(true) == 4 && e() == 4 && f(4.5) == 4.5
  assert g(true) == 1 && g(false) == 2
}
```

Each literal an argument lays out has its place among the data where the argument meets its type. What the members of a set lay out comes after it, where the function ends.

```ents
func both(comptime T: type, p: T, q: T) -> T => p
func pair(comptime T: type, p: (T, T), q: T) -> T => p.1
func pick(comptime T: type, p: [2]T, q: T) -> T => p[1]

func a() -> i64 => both(&1, &(2:i64)).*
func b(p: bool) -> i64 => both(if p { &3 } else { &4 }, &(5:i64)).*
func c() -> i64 => pair((&6, &7), &(8:i64)).*
func d() -> i64 => pick([&9, &10], &(11:i64)).*
func e() -> i32 => pick([&12, &13], &14).*
func f(p: bool) -> i64 => pick([&(15:i64), if p { &16 } else { &17 }], &18).*
func g() -> i64 => pick([(&19, 1), (&20, 2)], (&(21:i64), 3)).0.*

test "in the order they are laid out" {
  assert a() == 1 && b(true) == 3 && b(false) == 4
  assert c() == 7 && d() == 10 && e() == 13
  assert f(true) == 16 && f(false) == 17 && g() == 20
}
```

So a call that finds its types lays out what a call of the same function written by hand does, where that has it: in a set the type is what the place says, and a literal that has the type by itself has nothing to meet.

```ents
func f(comptime T: type, x: T, p: ?*T) -> u32 => 1
func g(comptime T: type, x: T, p: [2]*[2]T) -> u32 => 1
func h(comptime T: type, x: T, p: ([]*T, *T)) -> u32 => 1
func k(comptime T: type, x: T, p: (*[2]T, [][2]T)) -> u32 => 1
export func a(x: i32, c: bool) -> u32 => f(x, if c { &2 } else { &3 })
export func b(x: i32) -> u32 => g(x, [&[2, x], &[4, 5]])
export func c(x: i32) -> u32 => h(x, (&[&6, &7], &(8:i32)))
export func d(x: u32) -> u32 => k(x, (&[2, 3], &[[x, 15], [(16:u8), 17]]))
```

```ents same-wasm
func f(x: i32, p: ?*i32) -> u32 => 1
func g(x: i32, p: [2]*[2]i32) -> u32 => 1
func h(x: i32, p: ([]*i32, *i32)) -> u32 => 1
func k(x: u32, p: (*[2]u32, [][2]u32)) -> u32 => 1
export func a(x: i32, c: bool) -> u32 => f(x, if c { &2 } else { &3 })
export func b(x: i32) -> u32 => g(x, [&[2, x], &[4, 5]])
export func c(x: i32) -> u32 => h(x, (&[&6, &7], &(8:i32)))
export func d(x: u32) -> u32 => k(x, (&[2, 3], &[[x, 15], [(16:u8), 17]]))
```

```ents
func Pair(comptime T: type) -> type => (c: *T, next: ?*Pair(T))
func same(comptime T: type, p: T) -> T => p
export func run(b: u8) -> u8 {
  let r = same(Pair((a: i64, b: u8))(&(a: 0, b: b), &(c: &(b: b, a: 0), next: &(c: &(b: 3, a: 0), next: none))))
  return r.c.b
}
```

```ents same-wasm
type Pair = (c: *(a: i64, b: u8), next: ?*Pair)
func same(p: Pair) -> Pair => p
export func run(b: u8) -> u8 {
  let r = same(Pair(&(a: 0, b: b), &(c: &(b: b, a: 0), next: &(c: &(b: 3, a: 0), next: none))))
  return r.c.b
}
```

An address that holds a number of no type decides nothing: not beside another in the branches of an `if`, not two deep, and not of the type of an instance that others give.

```ents
func f(comptime T: type, x: T, p: *[1]*T) -> T => p[0].*
func count(comptime T: type, p: [2][]T) -> u32 => p[0].len + p[1].len
func only(comptime T: type, p: []T) -> u32 => p.len
func a(c: bool) -> i64 => f(0:i64, if c { &[&2] } else { &[&(5:u32)] })
func b(x: i8) -> u32 => only(&[&[x, 1], &[x, x, x]])
func c(x: i8) -> u32 => count([&[&[x, 1], &[x, x]], &[&[x, x, x]]])

test "a branch, and two deep" {
  assert a(true) == 2 && a(false) == 5
  assert b(1) == 2 && c(1) == 3
}
```

```ents
func f(comptime T: type, p: *T) -> u32 => 1
func g() -> u32 => (1, 2).f()
```

```errors
cannot infer T for 'f' from untyped literals: write .f(T) or give a literal its type
```

A none in an argument says nothing of a type parameter, and takes its type once the others have decided it, also where the elements of a slice hold nones at unlike depths.

```ents
type Node = (a: u8, next: ?*Node)
func Box(comptime T: type) -> type => (a: T, next: ?*Box(T))
func by_value(comptime T: type, b: Box(T)) -> u32 => sizeof(T)
func by_address(comptime T: type, b: *Box(T)) -> u32 => sizeof(T)
func in_slice(comptime T: type, b: []Box(T)) -> u32 => sizeof(T) + b.len
func a(x: u16) -> u32 => by_value((a: x, next: &(a: 1, next: none)))
func b(x: u16) -> u32 => by_address(&(a: x, next: &(a: 1, next: none)))
func c(x: u16) -> u32 => in_slice(&[(a: x, next: &(a: 1, next: none)), (a: 7, next: none)])
func d() -> u32 => by_address(&(a: 7:u16, next: none)) + by_value((a: 7:u8, next: none)) + in_slice(&[(a: 7:u64, next: none)])
func e(k: bool) -> u32 => by_value(if k { (a: 1:u8, next: &(a: 1, next: none)) } else { (a: 2, next: none) })
```

So it is of a none in a branch, whole or as a part of what the branch is, and of one that is the receiver.

```ents
func value(comptime T: type, p: ?*T, or: T) -> T => if let q = p { q.* } else { or }
func second(comptime T: type, p: (q0: T, q1: ?*T), or: T) -> T => if let q = p.q1 { q.* } else { or }
func a(c: bool) -> i32 => value(if c { none } else { &5 }, 3:i32)
func b(c: bool, x: i16, y: i64) -> i64 => second(if c { (q0: x, q1: none) } else { (q0: x, q1: &5) }, y)
func c() -> i32 => none.value(3:i32)

test "a none, or a literal" {
  assert a(true) == 3 && a(false) == 5
  assert b(true, 1, 7) == 7 && b(false, 1, 7) == 5
  assert c() == 3
}
```

Where nothing else decides the parameter, each none is told so.

```ents
func f(comptime T: type, p: [2]?*T) -> u32 => 1
func g() -> u32 => f([none, none])
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
```

The receiver of a method call is an argument like the others.

```ents
func Pair(comptime T: type) -> type => (a: T, b: T, next: ?*Pair(T))
func g2(comptime T: type, p0: *T) -> T => p0.*
func g3(comptime T: type, p0: *Pair(T)) -> T => p0.a
func one(p: *Pair(f32)) -> f32 => p.a
func a(s: f32) -> f32 => (&(a: s, b: s, next: none)).g2(Pair(f32)).a
func b(s: f32) -> f32 => (&(a: s, b: s, next: none)).one()
func c(s: f32) -> f32 => (&(a: s, b: s, next: none)).g3()
func d(s: f32) -> f32 => (&(a: s, b: s, next: none)).g3(f32)
func e(s: f32) -> f32 => (&(a: s, b: s, next: &(a: s, b: 1.0, next: none))).g3(f32)
func f(s: f32) -> f32 => (a: s, b: s, next: none).val()
func val(p: Pair(f32)) -> f32 => p.b
func g(s: f32) -> f32 => (a: s, b: s, next: &(a: s, b: 1.0, next: none)).val()
```

What a call in an argument lays out has its type there. It lies before what takes its type from the parameter.

```ents
func h(p: []i8) -> []i8 => p
func g(comptime T: type, p: T) -> T => p
func two(comptime T: type, p: T, q: T) -> T => p
func three(comptime T: type, p: T, q: T, r: T) -> T => p
func a(k: bool) -> u32 => g(if k { &[h(&[4:i8]), &[3]] } else { &[&[5], h(&[4:i8, 6])] }).len
func b(k: bool) -> u32 => two(&[&[1:i8], &[2]], g(&[h(&[4:i8]), &[3]])).len
func c(k: bool) -> u32 => two(g(&[h(&[4:i8]), &[3]]), &[&[1:i8], h(&[7, 7])]).len
func d(x: i8) -> u32 => two(h(&[x, 1]), &[x, 2:i8]).len + two(&[x, 2, 1], h(&[1, 1])).len
func e(x: i8) -> u32 => three(&[&[1:i8], h(&[8])], &[h(&[4:i8]), &[6]], g(&[&[7:i8], h(&[9, x])])).len
```

A value brings its type without its range. What lies behind an address brings all of its type, and `T` is one with a range where `T`'s class has such types and what is given before the address is known to be in it: from its type, a constant or a test.

```ents
data few: *[2]u32#4 = [1, 2]
func last(comptime T: type, x: T, xs: []T) -> T => x
func sum(comptime T: int, xs: []T) -> T { let s: T = 0  for x in xs { s += x }  return s }
func masked(n: u32) -> u32#4 => last(n & 3, few)
func tested(n: u32) -> u32#4 { return 0 when n >= 4  return last(n, few) }
func constant() -> u32#4 => last(3, few)
func narrow(n: u8#3) -> u32#4 => last(n, few)
func any(n: u32) -> u32 => last(n, few)
test "a range where it may be" { assert sum(few) == 3 && tested(3) == 3 && any(9) == 9 }
```

A field of a parameter's tuple is found in the argument by its name.

```ents
func pick(comptime A: type, comptime B: type, p: (a: A, b: B)) -> A => p.a
export func named(x: i64, y: u8) -> i64 => pick((b: y, a: x))
test "by name" { assert named(5, 6) == 5 }
```

```ents same-wasm
func pick(p: (a: i64, b: u8)) -> i64 => p.a
export func named(x: i64, y: u8) -> i64 => pick((b: y, a: x))
```

The address of a literal that has its type written on it is memory of that type: `T` is that, as it is for the address of a `data`, and not what the two agree on.

```ents
func has(comptime T: eq, xs: []T, x: T) -> u32 {
  for i in xs.len { return sizeof(T) when xs[i] == x }
  return 0
}
func typed() -> u32 => has(&[1, 2]:*[2]u8, 2:u32)
func after() -> u32 => has(&"ab":*[2]u8, 'b')
func open() -> u32 => has(&[1, 2], 2:u32)
test "the type that is written" { assert typed() == 1 && after() == 1 && open() == 4 }
```

What a `??` gives for a `[]T` or a `*T` is for reading, so its fallback may be a literal also where the left side is writable (reference 4.7).

```ents
func count(comptime T: type, xs: []T) -> u32 => xs.len
func first(comptime T: type, p: *T) -> T => p.*
func length(comptime n: u32, p: *[n]u8) -> u32 => n
func rest(xs: []mut u8, i: u32) -> u32 => count(xs[i..] ?? "ab")
func other(xs: []mut u8, ys: []u8, i: u32) -> u32 => count(xs[i..] ?? ys)
func at(p: ?*mut u8) -> u8 => first(p ?? &4)
func row(p: ?*mut [2]u8) -> u32 => length(p ?? &"cd")
data bytes = mut [1:u8, 2, 3]
test "the fallback" {
  assert rest(bytes[..], 1) == 2 && rest(bytes[..], 4) == 2 && other(bytes[..], "abcd", 9) == 4
  assert at(none) == 4 && at(&bytes[2]) == 3 && row(none) == 2
}
```

## What an instance is

A generic is compiled once for each set of types it is given, and a type is known by what it is: a name for a struct, a field's place in it and a range under a name say nothing of which instance a call is of.

```ents
type R = (a: u32#4, b: u32)
func last(comptime T: type, xs: []T, d: T) -> T {
  let r = d
  for x in xs { r = x }
  return r
}
data xs: *[3]R = [(1, 7), (2, 7), (3, 7)]
func named(d: u32) -> u32 => last(R, xs, (d & 3, 5)).a
func written(d: u32) -> u32 => last((a: u32#4, b: u32), xs, (d & 3, 5)).a
test "one instance for both" { assert named(9) == 3 && written(9) == 3 }
```

In an instance a type parameter is a name for its type, as a `type` above the function would be. So its parts keep the ranges they were declared with in a variable that writes no type, a struct's, a tuple's and a fixed array's alike, whichever call asked for the instance first and with what name.

```ents known-bug=#981
type R = (a: u32#4, b: u32)
func last(comptime T: type, xs: []T, d: T) -> T {
  let r = d
  for x in xs { r = x }
  return r
}
func written(xs: [](a: u32#4, b: u32), d: (a: u32#4, b: u32)) -> u32 => last(xs, d).b
func named(xs: []R, d: R) -> u32 => last(xs, d).b
```

```ents
type R = (a: u32#4, b: u32)
func last(comptime T: type, xs: []T, d: T) -> T {
  let r = d
  for x in xs { r = x }
  return r
}
func named(xs: []R, d: R) -> u32 => last(xs, d).b
func written(xs: [](a: u32#4, b: u32), d: (a: u32#4, b: u32)) -> u32 => last(xs, d).b
```

```ents known-bug=#981
func last(comptime T: type, xs: []T, d: T) -> T {
  let r = d
  for x in xs { r = x }
  return r
}
data pairs: *[2](u32#4, u32) = [(1, 7), (3, 8)]
data rows: *[2][2]u32#4 = [[1, 2], [3, 0]]
data letters: *[4]u8 = "abcd"
func pair(x: u32) -> u8 => letters[last(pairs, (x & 3, 5)).0]
func row(x: u32) -> u8 => letters[last(rows, [x & 3, 0])[0]]
test "a tuple and an array" { assert pair(9) == 'd' && row(9) == 'd' }
```

```ents
type S = [2]u32#4
data rows: *[2]S = [[1, 2], [3, 0]]
data letters: *[4]u8 = "abcd"
func last(xs: []S, d: S) -> S {
  let r = d
  for x in xs { r = x }
  return r
}
func row(x: u32) -> u8 => letters[last(rows, [x & 3, 0])[0]]
test "as it is by hand" { assert row(9) == 'd' }
```

Two types that name themselves are one where nothing on the way round tells them apart, and have one instance.

```ents
func List(comptime T: type) -> type => (next: ?*List(T), v: T)
type Bytes = (next: ?*Bytes, v: u8)
func size(comptime T: type, x: *T) -> u32 => sizeof(T)
func both(a: *List(u8), b: *Bytes) -> u32 => size(a) + size(b)
```

```ents same-wasm
type Bytes = (next: ?*Bytes, v: u8)
func size(x: *Bytes) -> u32 => sizeof(Bytes)
func both(a: *Bytes, b: *Bytes) -> u32 => size(a) + size(b)
```

A type that holds one made with functions has an instance for each of them, and one of its own where it is made with none.

```ents
func one(x: u32) -> u32 => 1
func two(x: u32) -> u32 => 2
func Set(comptime K: type, comptime hash: (K) -> u32) -> type => (n: u32, k: ?*K)
type A = (next: ?*A, s: Set(u32, one))
type B = (next: ?*B, s: Set(u32, two))
type C = (next: ?*C, s: Set(u32, one))
type D = (next: ?*D, s: (n: u32, k: ?*u32))
func size(comptime T: type, x: *T) -> u32 => sizeof(T)
func all(a: *A, b: *B, c: *C, d: *D) -> u32 => size(a) + size(b) + size(c) + size(d)
```

```ents same-wasm
func one(x: u32) -> u32 => 1
func two(x: u32) -> u32 => 2
type D = (next: ?*D, s: (n: u32, k: ?*u32))
func size_plain(x: *D) -> u32 => sizeof(D)
func size_one(x: *D) -> u32 => sizeof(D)
func size_two(x: *D) -> u32 => sizeof(D)
func all(a: *D, b: *D, c: *D, d: *D) -> u32 => size_one(a) + size_two(b) + size_one(c) + size_plain(d)
```

An instance that only an inline function asks for, which nothing calls, is not in the module, and neither is one that only a test asks for, nor what it lays out in memory.

```ents
func first(comptime T: type, x: T) -> u32 { let p = &[sizeof(T), 77]  return p[0] }
inline func unused(x: u8) -> u32 => first(x) + first((x, x))
func own(i: u32) -> u32 { let p = &[5:u32, 6]  return p[i & 1] }
export func used(i: u32) -> u32 => first(1:u64) + own(i)
test "of a type that nothing else asks for" { assert first(1:u16) == 2 }
```

```ents same-wasm
func first(x: u64) -> u32 { let p = &[8:u32, 77]  return p[0] }
func own(i: u32) -> u32 { let p = &[5:u32, 6]  return p[i & 1] }
export func used(i: u32) -> u32 => first(1:u64) + own(i)
```

What an instance that a test alone asks for lays out comes after the program's data, which lies where it does in a build with no tests.

```ents
func first(comptime T: type, x: T) -> u32 { let p = &[sizeof(T), 77]  return p[0] }
func place() -> u32 { let p = &[5:u32, 6]  return p as u32 }
test "the program's literal is the first" { assert first(1:u8) == 1 && place() == 8 }
```

The literals of an argument lie in memory where a plain function of the types found has them: in the order of the arguments, each before what its type is not known from.

```ents
func second(comptime T: type, a: *[2]T, b: *[2]u8, x: T) -> T => a[1]
export func f(x: i64) -> i64 => second(&[1, 2], &[3:u8, 4], x)
```

```ents same-wasm
func second(a: *[2]i64, b: *[2]u8, x: i64) -> i64 => a[1]
export func f(x: i64) -> i64 => second(&[1, 2], &[3:u8, 4], x)
```

What the check of a declaration laid out is no part of the module: a generic that nothing instantiates leaves nothing, and changes nothing of the functions after it.

```ents
func texts(comptime T: type, x: T) -> u32 { let p = "zzzz"  return p.len }
func arrays(comptime T: type, x: T) -> u32 { for i in 3 { let p = &[i, 2]  let q = &("ab", p) }  return 1 }
func length(x: []u8) -> u32 => x.len
export func bytes() -> u32 => length(&[1, 2, 3])
export func held(n: u32) -> u32 { let p = &[n, 2, 3]  let q = &("ab", p)  return q.1[1] }
```

```ents same-wasm
func length(x: []u8) -> u32 => x.len
export func bytes() -> u32 => length(&[1, 2, 3])
export func held(n: u32) -> u32 { let p = &[n, 2, 3]  let q = &("ab", p)  return q.1[1] }
```

Nor is an address that it holds a value of the program, which may have a memory of no pages where it has none.

```ents
memory 0
func size(comptime T: type, p: *T) -> u32 { let q = p  return sizeof(T) }
export func f() -> u32 => 1
```

## Rejected at the declaration

Each of these is one mistake and one error.

A comptime parameter of a float type. A comptime parameter is a type, an integer or a function.

```ents
func f(comptime r: f64) -> u32 => 0
```

```errors
comptime parameter 'r' is f64: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
```

A `bool` is no value parameter: with no compile-time `if`, it would choose nothing.

```ents
func f(comptime ok: bool) -> u32 => 0
```

```errors
comptime parameter 'ok' is bool: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
```

A type parameter with a lower-case name.

```ents
func f(comptime t: type) -> u32 => 0
```

```errors
a type parameter's name starts with an upper-case letter: write 'comptime T: type'
```

Two parameters of one name, whether or not it is called.

```ents known-bug=#1012
func f(comptime T: type, xs: []mut T, n: u32, xs: []T) -> u32 => n
func g(comptime T: type, x: T, x: T) -> T => x
func h(a: u8) -> u8 => g(a, a)
```

```errors
parameter 'xs' is declared twice
parameter 'x' is declared twice
```

A type parameter without `comptime`.

```ents
func f(T: type, a: T) -> u32 => 0
```

```errors
a parameter of type 'type' must be comptime: write 'comptime T: type'
```

A parameter without a name.

```ents
func f(comptime T: type, u32) -> u32 => 0
```

```errors
a generic function's parameters need names
```

A generic function without a name.

```ents
func (comptime T: type, a: T) -> T => a
```

```errors
a generic function needs a name
```

A type parameter with the name of a type of the module, declared before or after.

```ents
func f(comptime Pt: type, a: Pt) -> u32 => 0

type Pt = (q: i32, r: i32)
```

```errors
type parameter 'Pt' has the name of a type declared in this module
```

A type parameter declared twice.

```ents
func f(comptime T: type, comptime T: type, a: T) -> u32 => 0
```

```errors
type parameter 'T' is declared twice
```

A generic function declared inside a test. Its calls say nothing more.

```ents
test "local generic" {
  func id(comptime T: type, a: T) -> T => a
  let x: u8 = 1
  assert id(x) == 1
  assert id(u8, 2) == 2
}
```

```errors
a generic function is declared at module level, not inside a test
```

A generic function with the name of another function.

```ents
func max(a: u32, b: u32) -> u32 => a

func max(comptime T: type, a: T, b: T) -> T => a
```

```errors
'max' is already declared
```

A name that a global, a def, a data declaration or an import takes after a generic function has it.

```ents
func count(comptime T: type, a: T) -> T => a

global count: u32 = 0

export func f() -> u32 => count + count(u32, 1)
```

```errors
'count' is already declared: a generic function's name is unique in its module
```

A generic function imported from the host.

```ents
import "env" "max" func max(comptime T: type, a: T, b: T) -> T
```

```errors
a host import cannot have comptime parameters
```

## Rejected at the call

The wrong number of arguments. Type parameters are all written or all left out.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: u32) -> u32 => max(a)
```

```errors
'max' expects 2 arguments, or 3 with its type argument written; got 1
```

Named arguments.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: u32) -> u32 => max(a: a, b: 1)
```

```errors
'max' takes positional arguments
```

A type parameter that no argument mentions. The type the call is used as does not decide it.

```ents
func zero(comptime T: int) -> T => 0

func f() -> u32 {
  let x: u32 = zero()
  return x
}
```

```errors
cannot infer T for 'zero': write the type argument, as in zero(u32)
```

The two literal arguments in a tuple agree on their default `i32`, which cannot widen to `u32`.

```ents
func keep(comptime T: type, p: (T, T)) -> T => p.0

func f() -> u32 => keep((1, 2))
```

```errors
cannot assign i32 to u32
```

A register array needs an address to supply a slice. A typed element also determines the type of the other elements. (A typed constant would fit the `i32` by its value: `[3:u32, 5, 5]` gets as far as the slice's address.)

```ents
func count(comptime T: type, xs: []T, x: T) -> u32 => xs.len

func f(a: u32) -> u32 => count([a, 5, 5], 5)
```

```errors
cannot assign u32 to i32
```

A function type is laid over the type of the function value given for it, part by part. Whether the value fits is the ordinary argument check, afterwards: here `T` is found in the result, and `add` is then not a `(u32) -> u32`.

```ents
func apply(comptime T: type, f: (T) -> T, x: T) -> T => x

func f(add: (a: u32, b: u32) -> u32) -> u32 => apply(add, 3)
```

```errors
argument 1: cannot assign func(a: u32, b: u32) -> u32 to func(u32) -> u32
```

A value where a type is needed.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: u32) -> u32 => max(a, a, a)
```

```errors
argument 1 of 'max' must be a type: T is a type parameter
```

A type where a value is needed.

```ents
type Pt = (q: i32, r: i32)
func takes(x: f64) -> f64 => x

func f() -> f64 => takes(Pt)
```

```errors
'Pt' is a type; a type can only be passed for a comptime parameter
```

The same for a primitive type. This call is one argument short of the form that writes the type, so it is the form that leaves it out, and `u32` stands where `a` goes.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(x: u32) -> u32 => max(u32, x)
```

```errors
'u32' is a type; a type can only be passed for a comptime parameter
```

An argument that has no value.

```ents
func nothing() { }
func id(comptime T: type, a: T) -> T => a

export func f() { id(nothing()) }
```

```errors
argument 1 of 'id' has no value
```

`()` as a type argument.

```ents
type Unit = ()
func id(comptime T: type, a: T) -> T => a

export func f(u: Unit) { id(Unit, u) }
```

```errors
type argument T of 'id' cannot be (): it has no values
```

An argument must fit the type parameter. With literal arguments alone it defaults.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: u8) -> u8 => max(a, 1000)
func g() -> u8 => max(1, 2)
```

```errors
argument 2: cannot assign int(1000) to u8
cannot assign i32 to u8
```

A parameter that holds `T` in a shape decides it exactly: memory is not widened, so a wider argument for `T` itself is refused.

```ents
func has(comptime T: eq, xs: []T, x: T) -> bool => xs.len > 0

func f(xs: []u8, n: u32) -> bool => has(xs, n)
```

```errors
argument 2: cannot assign u32 to u8
```

Concrete arguments for one type parameter must agree.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(a: i32, b: u64) -> u64 => max(a, b)
```

```errors
cannot infer T for 'max': its arguments are i32 and u64
```

So must literals with names and without, as the elements of an array must. Where the type is written each is one of it.

```ents
func second(comptime T: type, x: T, y: T) -> T => y

func numbers() -> i64 => second((a: 1:i64, b: 2), (3, 4)).0
func addresses() -> i64 => second((3, &4), (a: 1:i64, b: &2)).0
```

```errors
cannot infer T for 'second': its arguments are (a: i64, b: int(2)) and (int(3), int(4)) (cast one side explicitly)
cannot infer T for 'second': its arguments are (a: i64, b: *int(2)) and (int(3), *int(4)) (cast one side explicitly)
```

```ents
type Pair = (a: i64, b: *i32)
func second(comptime T: type, x: T, y: T) -> T => y

func written() -> i64 => second(Pair, (a: 1:i64, b: &2), (3, &4)).a
func beside(p: *i32) -> i64 => second((a: 1:i64, b: p), (5, &4)).a

test "a literal without names beside one with a type for each part" {
  assert written() == 3
  assert beside(&7) == 5
}
```

A generic function used as a value.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func takes(x: f64) -> f64 => x

func f() -> f64 => takes(max)
```

```errors
generic function 'max' must be called
```

A failed call says nothing about what its result is used for, nor about its fields.

```ents
type Pt = (q: i32, r: i32)
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func takes(x: f64) -> f64 => x

func g(a: Pt) -> i32 {
  let p = max(a)
  return p.q + p.r
}
```

```errors
'max' expects 2 arguments, or 3 with its type argument written; got 1
```

The empty literal says no type, behind an address either.

```ents
func count(comptime T: type, s: []T) -> u32 => s.len
func f() -> u32 => count(&[])
```

```errors
cannot infer T for 'count': write the type argument, as in count(u32, ...)
```

An array with no `&` where a slice is asked for would be refused with one too where an element has another type: that is what is said.

```ents
func plain(xs: []i32) -> u32 => xs.len
func f(a: u32) -> u32 => plain([a, 5, 5])
```

```errors
cannot assign u32 to i32
```

An argument with an error of its own decides nothing: the call adds no error about the type it would have guessed.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func f(x: u32) -> u32 => max(nope, x)
```

```errors
unknown identifier 'nope'
```

A type parameter that a none alone would decide is not found, whatever is around the none.

```ents
func any(comptime T: type, b: T) -> u32 => sizeof(T)
func at(comptime T: type, b: *T) -> u32 => sizeof(T)
func all(comptime T: type, b: []T) -> u32 => sizeof(T)
func a() -> u32 => any(&(a: 1:u8, next: none))
func b() -> u32 => at(&(a: 1:u8, next: none))
func c() -> u32 => all(&[(a: 1:u8, next: none)])
func d(p: *u8) -> u32 => all(&[none, p])
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
cannot assign none to *u8: only an optional (?*T, ?[]T) has a none
```

What a value brings is `T` without its range, also in a struct: what comes back of it is any number.

```ents
func keep(comptime T: type, x: T) -> T => x
func at(t: *[8]u32, e: (a: u32#8, b: u32)) -> u32 => t[keep(e).a]
```

```errors
runtime index on *[8]u32 requires 'if let' or '??'
```

An argument is what is known of it where it is read. What a later one shows is known after that one, as in the call of a plain function.

```ents
data rows: *[2](u32#4, u32) = [(1, 2), (2, 3)]
func first(comptime T: type, x: T, xs: []T) -> T => x
func second(comptime T: type, xs: []T, x: T) -> T => x
func early(n: u32) -> u32 { let i = (n, 5:u32)  return first(i, if i.0 < 4 { rows[0..1] } else { return 77 }).0 }
func method(n: u32) -> u32 { let i = (n, 5:u32)  return i.first(if i.0 < 4 { rows[0..1] } else { return 77 }).0 }
```

```errors
argument 1: cannot assign (u32, u32) to (u32#4, u32)
receiver: cannot assign (u32, u32) to (u32#4, u32)
```

A literal that has its type written on it decides `T` by itself, and the other argument has to fit that.

```ents
func f(comptime T: type, s: []T, x: T) -> u32 => s.len
export func main(x: u32) -> u32 => f(&[1, 2]:*[2]u8, x) + f(&[1, 2]:*[2]u8, 300:u32) + f(&"ab":*[2]u8, x)
```

```errors
argument 2: cannot assign u32 to u8
argument 2: cannot assign u32 to u8: 300 does not fit
argument 2: cannot assign u32 to u8
```

Where a parameter writes, the fallback of a writable left side has to be writable, and so it has where a `T` takes the whole.

```ents
func fill(comptime T: type, xs: []mut T) -> u32 => xs.len
func id(comptime T: type, x: T) -> T => x
export func main(xs: []mut u8, p: ?*mut u8, i: u32) -> u32 => fill(xs[i..] ?? "") + id(p ?? &4).*
```

```errors
a literal is constant: write `[]` for an empty []mut u8
a literal is constant, and a *mut u8 is writable: declare a cell, `data name: *mut u8 = mut 4`, and use its name, or allocate the memory (lib/stack.ents)
```

Where literals alone decide `T` it is their default, and one that is too large for that is told a type that holds all of them.

```ents
func same(comptime T: type, a: T, b: T) -> T => a
func pair(comptime T: type, a: T, b: []T) -> T => a
func id(comptime T: type, a: T) -> T => a
def all = 0xffffffff
export func main() {
  let a = same(all, 1)
  let b = same(-1, 0xffffffff)
  let c = same(1, if true { 5000000000 } else { -1 })
  let d = pair(5000000000, &[-1, 2])
  let e = id(5000000000)
  let f = id(i32, 5000000000)
}
```

```errors
argument 1: 4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
argument 2: 4294967295 doesn't fit i32: write 4294967295:i64
argument 2: 5000000000 doesn't fit i32: write 5000000000:i64
argument 1: 5000000000 doesn't fit i32: write 5000000000:i64
argument 1: 5000000000 doesn't fit i32: write the type it is used as, 5000000000:i64 or 5000000000:u64
argument 2: 5000000000 doesn't fit i32
```

## Rejected where it is declared

A generic's body is checked once, where it is declared, for every type its type parameters could be given: a type parameter has what its classes allow, and nothing else.

The comparisons of `ord` do not give arithmetic or numeric builtins.

```ents
func add(comptime T: ord, x: T) -> T => x + x
func magnitude(comptime T: ord, x: T) -> T => abs(x)
func low(comptime T: ord, x: T) -> T => min(x, x)
func high(comptime T: ord, x: T) -> T => max(x, x)
```

```errors
'+' needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
abs needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
min needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
max needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
```

An operator the class does not give.

```ents
func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }
func min(comptime T: eq, a: T, b: T) -> T => if a < b { a } else { b }
```

```errors
'>' needs T to be ord: declare comptime T: ord
'<' needs T to be ord, and T is eq: declare comptime T: ord
```

A unary operator or a compound assignment the class does not give.

```ents
func neg(comptime T: ord, a: T) -> T => -a
func inv(comptime T: ord, a: T) -> T => ~a
func not(comptime T: type, a: T) -> bool => !a
func twice(comptime T: eq, a: T) -> T {
  let b = a
  b += a
  return b
}
func shift(comptime T: int, a: T) -> T {
  let b = a
  b <<= 8
  return b
}
```

```errors
'-' needs T to be int or float, and T is ord: declare comptime T: int or comptime T: float
'~' needs T to be int, and T is ord: declare comptime T: int
operand of '!' must be bool, not T
'+=' needs T to be int or float, and T is eq: declare comptime T: int or comptime T: float
shift count 8 is not below the width of every type T: int may be, which is 8 bits at least
```

An `int` is never a `float`, nor a `float` an `int`: no class gives a type parameter both.

```ents
func root(comptime T: float, x: T) -> T => sqrt(x)
func a(comptime T: int, x: T) -> T => sqrt(x)
func b(comptime T: int, x: T) -> T => root(x)
func c(comptime T: float, x: T) -> T => x & x
```

```errors
sqrt needs T to be float, and T is int: no type is both int and float
'root' needs T: float, and T is not float: no type is both int and float
'&' needs T to be int, and T is float: no type is both float and int
```

A constant that is not a value of every type of the class.

```ents
func over(comptime T: int, x: T) -> bool => x > 128
func big(comptime T: float) -> T => 3.5e38
func fraction(comptime T: type) -> T => 0.5
func half(comptime T: int, x: T) -> T => x * 0.5
func none_(comptime T: ord, x: T) -> bool => x > 0
```

```errors
128 is not a value of every type T: int may be, such as i8
3.5e38 is not a value of every type T: float may be, such as f32
0.5 is not a value of the type parameter T, which may be no number: declare comptime T: float
0.5 is not a value of every type T: int may be, such as i8
0 is not a value of the type parameter T: ord, which may be no number: declare comptime T: int
```

A shift needs an integer count. Division by the literal `0` is an error for every type of the class. Casting the divisor to `T` gives a concrete operand.

```ents
func d(comptime T: int, x: T) -> T => x << 1.5
func e(comptime T: int, x: T) -> T => x / 0
func f(comptime T: int, x: T) -> T {
  let y = x
  y %= 0
  return y
}
func g(comptime T: int, x: T) -> T => x / (0 as T)
```

```errors
shift count must be an integer, not float(1.5)
integer '/' by zero: it always traps
integer '%' by zero: it always traps
```

A cast is accepted where it is one for every type of the class.

```ents
func f(comptime T: float, x: T) -> u128 => x as u128
func h(comptime T: int, x: T) -> u64 => x as u64
```

```errors
cannot cast T to u128 where T is f32: not supported yet
```

A literal in the operand leaves the same restriction on the class, even in a declaration with a value parameter.

```ents
func f(comptime T: int, comptime n: u32, x: T) -> u32 => (x + 1) as u32
```

```errors
cannot cast T to u32 where T is i64: write (x + 1) to u32
```

An unused generic still reports an invalid conversion. Widths, limits, literals in the operand and a written bound are the same in every sample.

```ents
func f1(comptime n: u32, x: f64) -> bool => x as bool
func f2(comptime n: u32, x: f64) -> i8 => x within i8
func f3(comptime n: u32, x: u64) -> u8 => (x + 1) as u8
func f4(comptime n: u32, x: u64) -> u32 => x as u32
func f5(comptime n: u32, comptime T: int, x: f64) -> T => x within T
func f6(comptime n: u32, x: u64) -> u32 => x as u32#16
func f7(comptime n: u32, x: u64) -> u32 => x as u32#(n + 1)
```

```errors
cannot cast f64 to bool: compare it instead (x != 0.0)
x within i8 on an f64 has no wasm instruction: saturate to 32 bits
(x + 1) as u8 on a u64 drops its high 32 bits: write (x + 1) to u8
x as u32 on a u64 drops its high 32 bits: write x to u32
cannot cast f64 to T where T is i8: saturate to 32 bits
x as u32#16 on a u64 drops its high 32 bits: write x to u32#16
x as u32#(n + 1) on a u64 drops its high 32 bits: write x to u32#(n + 1)
```

Where a value parameter or a type parameter's size is among the numbers, the declaration says what is wrong for every number, and what some number may make right is the instance's: a divisor, a shift count, or a length of `n / 1024`, which is 0 for a small `n` only.

```ents
func d1(comptime a: u32, comptime b: u32, x: u32) -> u32 => x / (a - b)
func d2(comptime n: u32, x: u32) -> u32 => x / (n / 1024)
func d3(comptime T: int, x: T) -> T => x / ((sizeof([2]T) - sizeof(T)) as T)
func bad(comptime n: u32, x: *[1]u32) -> u32 => x[4]
func worse(comptime n: u32, x: *[n]u32) -> u32 => nope(x)
func sh(comptime a: u32, comptime b: u32, x: u32) -> u32 => x << (32 + a - b)
func cut(comptime n: u32, p: *[n / 1024]u8) -> *[1]u8 => p
func mix(comptime n: u32, comptime T: int, comptime U: int, x: T, y: U) -> T => x + y
func add(comptime T: type, comptime n: u32, x: T) -> T => x + n
func fit(comptime T: int, comptime n: u32, x: T) -> T => x + (128 >> (n / 1024))
func not(comptime n: u32, comptime T: type, x: T) -> bool => !x
func call(comptime T: type, comptime h: (*[sizeof(T)]u8) -> u8, p: *[sizeof(T)]u8) -> u8 => h(p)
func take(p: *[1]u8) -> u8 => p[0]
func pass(comptime n: u32, x: *[n / 1024]u8) -> u8 => take(x)
func keep(comptime T: type, comptime n: u32, x: T) -> u32 => x

export func k(x: u32) -> u32 => d1(5, 3, x) + d2(2048, x) + d3(x) + sh(1, 2, x)
```

```errors
index 4 out of bounds for *[1]u32
unknown identifier 'nope'
mismatched operands for '+': T and U
'+' cannot be applied to T and u32: a value of the type parameter T meets one of T or a constant
'+' cannot be applied to T and i32: a value of the type parameter T meets one of T or a constant
operand of '!' must be bool, not T
cannot assign T to u32
```

`n` is a `u32` constant in each instance ([8.7](../docs/encantis.md#inside-the-function)), so `x + n` adds a `u32` to a `T`, and `128 >> (n / 1024)` shifts an untyped `128` by a typed count, which makes it the `i32` it defaults to: neither depends on the number.

What a number may be is worked out from the types of the parameters, and from what memory holds. The declaration is refused where no number in it is right, and not where the largest or the smallest one is.

```ents
func Vec(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), items: [n]T)
func count(xs: []u32) -> u32 => xs.len

func pop(comptime n: u32, comptime T: int, v: *mut Vec(n, T)) { v.len = v.len - 1 }
func part(comptime n: u32, xs: *[n]u32, a: u32, b: u32) -> u32 {
  assert a <= b
  return count(xs[a..b])
}
func at(comptime n: u8, p: *[n]u8) -> u8 => p[255]
func below(comptime n: u8) -> u32#n => 255
func byte(comptime n: u8, x: u8) -> u32#n => x
func longer(comptime n: u8, p: *[256]u8) -> *[n]u8 => p
```

```errors
cannot assign u32 to u32#(n + 1)
no function 'count' accepts (?[]u32)
index 255 out of bounds for *[n]u8
cannot assign int(255) to u32#n
cannot assign u8 to u32#n
cannot assign *[256]u8 to *[n]u8
```

A step that fits its type for no number is refused at the declaration too. So is `pop` for elements of any type: `n + 1` is no `u32` for 4294967295, the only `n` that would make the place of `len` a whole `u32`.

```ents
func Vec(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), items: [n]T)

func pop(comptime n: u32, comptime T: type, v: *mut Vec(n, T)) { v.len = v.len - 1 }
func far(comptime n: u32) -> u32 => (n + 5000000) * 1000
func under(comptime n: u8) -> u8 => 0:u8 - n - 1
```

```errors
cannot assign u32 to u32#(n + 1)
this is at least 5000000000 for every number it can be given, which does not fit u32
this is at most -1 for every number it can be given, which does not fit u8
```

One number further each is right for one, and so the declaration is accepted: `pop` for 4294967295 elements of no bytes, with `n + 1` in a type that holds it, `least` and `zero` for that number alone, the others for 255.

```ents
func Vec(comptime n: u32, comptime T: type) -> type => (len: u32#((n as u64) + 1), items: [n]T)

func pop(comptime n: u32, comptime T: type, v: *mut Vec(n, T)) { v.len = v.len - 1 }
func least(comptime n: u32) -> u32 => n - 4294967295
func zero(comptime n: u32) -> u32 => -(n - 4294967295)
func at(comptime n: u8, p: *[n]u8) -> u8 => p[254]
func below(comptime n: u8) -> u32#n => 254
func byte(comptime n: u8, x: u8) -> u32#((n as u32) + 1) => x
func longer(comptime n: u8, p: *[255]u8) -> *[n]u8 => p

export func f(v: *mut Vec(4294967295, [0]u8), p: *[255]u8, x: u8) -> u32 {
  pop(v)
  return at(p) + below(255) + byte(255, x) + longer(255, p)[0] + least(4294967295) + zero(4294967295)
}
```

The type of a value parameter may name the others, of a function and of a generic type, in any order but a circle: an `m` of type `u32#(n + 1)` is at most `n`.

```ents
func Window(comptime cap: u32, comptime used: u32#(cap + 1)) -> type => (items: [cap]u8, at: u32#(used + 1))

func start(comptime m: u32#(n + 1), comptime n: u32, w: *mut Window(n, m)) { w.at = m }
func most(comptime n: u32, comptime m: u32#(n + 1), x: u16) -> u32#(m + 1) => x

export func f(w: *mut Window(8, 8), x: u16) -> u32 {
  start(8, 8, w)
  return most(65535, 65535, x)
}
```

```ents
func Window(comptime cap: u32, comptime used: u32#(cap + 1)) -> type => (items: [cap]u8, at: u32#(used + 1))
func most(comptime n: u8, comptime m: u32#(n + 1), x: u16) -> u32#(m + 1) => x
func least(comptime n: u32, comptime m: u32#(n + 1), x: u32#n) -> u32 => x + m
func own(comptime m: u32#(m + 1), x: u32) -> u32 => x
func round(comptime a: u32#(b + 1), comptime b: u32#(a + 1), x: u32) -> u32 => x

export func f(w: *Window(8, 9), x: u32) -> u32 => least(300, 301, 7) + x
```

```errors
the type of comptime parameter 'm' needs its own number
the type of comptime parameter 'a' needs its own number
the type of comptime parameter 'b' needs its own number
argument 2 of 'Window': cannot assign int(9) to u32#9
cannot assign u16 to u32#(m + 1)
argument 2: cannot assign int(301) to u32#301
```

An error in a generic type's length or bound gives it in the parameters of the function. A step fits its type, so what is left of one is at most what is left of the type's largest number.

```ents
func W(comptime k: u16) -> type => (a: u32#(k + 1))

func top(comptime n: u512, x: u32) -> u32#(((n * n * n) >> 250) >> 250) => x
func put(comptime n: u16, w: *mut W(n)) { w.a = 70000 }
func half(comptime n: u16, w: *mut W(n / 2), x: u32) { w.a = x }
func cut(comptime n: u8, p: *[n]u8) -> []u8 => p[0..300]
```

```errors
cannot assign u32 to u32#(((n * n * n) >> 250) >> 250)
cannot assign int(70000) to u32#(n + 1)
cannot assign u32 to u32#((n / 2) + 1)
range 0..300 is out of bounds for *[n]u8
```

A mistake of a body hides nothing of what an instance's numbers make wrong in another statement, and is said once.

```ents
func g(comptime T: type, x: u32) -> u32 {
  let y = nope
  let a: *[sizeof(T)]u8 = 64 as *[4]u8
  return x
}
export func f(x: u32) -> u32 => g(u8, x) + g(u32, x)
```

```errors
unknown identifier 'nope'
cannot assign *[4]u8 to *[1]u8, in g(T = u8)
```

A generic nothing calls is not left to its instances: a value of another kind, elements of another type, and an index that no length proves are wrong for every number.

```ents
export func clear(comptime n: u32, v: *mut u32#n) { v.* = true }
export func get(comptime n: u32, comptime T: type, p: *[n]T, i: u32#n) -> T => i
export func last(comptime n: u32, comptime T: type, p: *[n]T, len: u32) -> T => p[len - 1]
export func same(comptime n: u32, a: *[4]bool) -> *[4]u32 => a
export func put(comptime n: u32, p: *mut [n]u8, i: u32#n, x: u32) { p[i] = x }
export func bytes(comptime T: type, p: *[sizeof(T)]bool) -> *[sizeof(T)]u8 => p
export func next(comptime n: u32, comptime T: type, i: u32#n) -> T => i + 1
```

```errors
cannot assign bool to u32#n
cannot assign u32#n to T
runtime index on *[n]T requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign *[4]bool to *[4]u32
cannot assign u32 to u8
cannot assign *[sizeof(T)]bool to *[sizeof(T)]u8
cannot assign u32#(n + 1) to T
```

A number decides the range of a value, and never its base type: a difference from a plain `u32` has no range, and a value or a type that the number is not in is checked as in any function. The value parameter may be of any unsigned type, and of one with a range.

```ents
func d(comptime n: u32, x: u32, y: u32#n) -> i32 => x - y
func e(comptime n: u32, x: u8) -> u8 => x + n
func g(comptime n: u32, p: *[4]u8, q: *[n]u8) -> *[5]u8 => p
func h(comptime n: u8, p: *[n]u8) -> bool => p[0]
func k(comptime n: u32#65, x: u64) -> bool {
  let y: u32#n = 0
  return y
}
```

```errors
cannot assign u32 to i32
cannot assign u32 to u8
cannot assign *[4]u8 to *[5]u8
cannot assign u8 to bool
cannot assign u32#n to bool
```

Two numbers are compared by their difference, in which what both are computed from cancels: an index of `n` is past an `[n]T` for every `n`, in each kind of place.

```ents
func Ring(comptime n: u32) -> type => (head: u32#n, items: [n]u8)

func last(comptime n: u32, p: *[n]u8) -> u8 => p[n]
func len(comptime n: u32, p: *[n]u8) -> u8 => p[p.len]
func held(comptime n: u32, v: [n]u8) -> u8 => v[n]
func put(comptime n: u32, p: *mut [n * 2]u8) { p[n * 2 + 1] = 1 }
func at(comptime n: u32, p: *[n]u8) -> *u8 => &p[n]
func two(comptime a: u32, comptime b: u32, p: *[a + b]u8) -> u8 => p[b + a]
func half(comptime n: u32, p: *[n / 2]u8) -> u8 => p[n / 2]
func shift(comptime n: u32, p: *mut [n]u8) { for i in n { p[i + 1] = p[i] } }
func each(comptime n: u32, p: *[n]u8, q: *[n + 2]u8) -> u32 {
  let t: u32 = 0
  for i, x in q { t += p[i] + x }
  return t
}
func rest(comptime n: u32, p: *[n]u8, x: u32) -> u8 => p[x % (n + 1)]
func all(comptime n: u32, p: *[n]u8) -> []u8 => p[0..n + 1]
func from(comptime n: u32, p: *[n]u8) -> []u8 => p[n + 1..]
func grow(comptime n: u32, p: *[n]u8) -> *[n + 1]u8 => p
func narrow(comptime n: u32, x: u32#(n + 1)) -> u32#n => x
func next(comptime n: u32, r: *mut Ring(n)) { r.head = r.head + 1 }
func more(comptime n: u32, r: *mut Ring(n)) { r.head += 1 }
func number(comptime n: u32) -> u32#n => n
func below(comptime n: u32, p: *mut [n]u8, x: u32) { if x < n { p[x + 1] = 1 } }
func upto(comptime n: u32, p: *[n]u8, x: u32) -> u8 => if x <= p.len { p[x] } else { 0 }
func pair(comptime n: u32, p: *[n]u8, i: u32#n) -> u8 {
  let (a, b) = (i, i + 1)
  return p[a] + p[b]
}
func less(comptime n: u32) -> u32 => (n - 1) - n
```

```errors
index n out of bounds for *[n]u8
index n out of bounds for *[n]u8
index n out of bounds for [n]u8
index (n * 2) + 1 out of bounds for *mut [n * 2]u8
index n out of bounds for *[n]u8
index b + a out of bounds for *[a + b]u8
index n / 2 out of bounds for *[n / 2]u8
index type u32#(n + 1) may exceed *mut [n]u8 bounds — narrow the index range to fit, or use if let on its address (&xs[i])
index type u32#(n + 2) may exceed *[n]u8 bounds — narrow the index range to fit, or use '??'
index type u32#(n + 1) may exceed *[n]u8 bounds — narrow the index range to fit, or use '??'
range 0..n + 1 is out of bounds for *[n]u8
range n + 1..n is out of bounds for *[n]u8
cannot assign *[n]u8 to *[n + 1]u8
cannot assign u32#(n + 1) to u32#n
cannot assign u32#(n + 1) to u32#n
cannot assign u32#(n + 1) to u32#n (the result of '+=')
cannot assign u32 to u32#n: n does not fit
index type u32#(n + 1) may exceed *mut [n]u8 bounds — narrow the index range to fit, or use if let on its address (&xs[i])
index type u32#(n + 1) may exceed *[n]u8 bounds — narrow the index range to fit, or use '??'
index type u32#(n + 1) may exceed *[n]u8 bounds — narrow the index range to fit, or use '??'
this is at most -1 for every number it can be given, which does not fit u32
```

What some number makes right is none of these: another parameter, a number computed another way, a variable that a comparison narrows by one, and an element that a number picks, which is any of them.

```ents
func Ring(comptime n: u32) -> type => (head: u32#n, items: [n]u8)

func last(comptime n: u32, p: *[n]u8) -> u8 => p[n - 1]
func other(comptime n: u32, comptime m: u32, p: *[n]u8) -> u8 => p[m]
func half(comptime n: u32, p: *[n]u8) -> u8 => p[n / 2]
func shift(comptime n: u32, p: *mut [n]u8) { for i in n - 1 { p[i + 1] = p[i] } }
func empty(comptime n: u32, p: *[n]u8) -> []u8 => p[n..n]
func next(comptime n: u32, r: *mut Ring(n)) { r.head = (r.head + 1) % n }
func checked(comptime n: u32, p: *[n]u8, i: u32#(n + 1)) -> u8 => p[i] ?? 0
func below(comptime n: u32, comptime m: u32, x: u32#(n + 1)) -> u32#n {
  if x < m { return x }
  return 0
}
func under(comptime n: u32, comptime m: u32, x: u32#(n + 1), y: u32#m) -> u32#n => if x < y { x } else { 0 }
func one(comptime n: u32, i: u32#2, j: u32#1, p: *[1]u8) -> u8 {
  let a = [i, j]
  return p[a[n % 2]]
}
func compared(comptime n: u32, x: u32, y: u32, p: *[1]u8) -> u8 {
  let a = [x, y]
  return if a[n % 2] < 1 { p[a[1]] } else { 0 }
}
func nothing(comptime n: u32, x: u32, p: *[1]u8) -> u8 => if x < n - n { p[x * x] } else { 0 }
func either(comptime n: u32, comptime m: u32, c: bool, x: u32#(n + 1), y: u32#m) -> u32#(n + 1) => if c { x } else { y }

export func a(x: u32#9) -> u32 => below(8, 8, x) + under(8, 8, x, 3)
export func b(x: u32, p: *[1]u8) -> u8 => one(1, 1, 0, p) + compared(1, x, x, p) + nothing(7, x, p)
```

An array held by value is too large for a declaration only where it is with the least length; its uses are checked where it may be.

```ents
func few(comptime n: u32, a: [n * 10000]u8) -> bool => a[0]
func part(comptime n: u32, a: (u8, [n * 10000]u16)) -> u8 {
  let (x, y) = a
  return y[n]
}
func copy(comptime n: u32, p: *[n * 400000000]u8) -> bool {
  let x = p.*
  let y = [0:u8; n * 400000000]
  return x[0] + y[0]
}
func fine(comptime n: u32, a: [n * 10000]u8) -> u8 => a[n]
func many(comptime n: u32, a: [n + 70000]u8) -> u8 => a[0]
```

```errors
cannot assign u8 to bool
cannot assign u16 to u8
cannot assign u8 to bool
type '[n + 70000]u8' is too large: written out in full it has more than 65536 parts
```

A range that some number gives is left to the instances.

```ents
func mask(comptime n: u32, x: u32) -> u8 => x & n
func rest(comptime n: u32, x: u32) -> u8 => x % n
func less(comptime n: u32, x: u32) -> u8 => if x < n { x } else { 0 }
func sum(comptime n: u32, x: u32#n, y: u32#n) -> u8 => x + y
```

A range of a slice from a value parameter is the whole slice for 0, and so is left to the instances.

```ents
func from(comptime n: u32, s: []u8) -> []u8 => s[n..]

export func all(s: []u8) -> []u8 => from(0, s)
```

A value array held in registers is indexed by constants only, whatever its length.

```ents
func total(comptime n: u32, v: [n]u32) -> u32 {
  let s: u32 = 0
  for i in n {
    s += v[i]
  }
  return s
}

export func g(v: [4]u32) -> u32 => total(v)
```

```errors
dynamic index on value type [n]u32 — use a pointer or slice for dynamic access
```

A value parameter is a number also in a function parameter's type.

```ents
func f2(comptime n: u32, p: *[n]u8, comptime g: (*[n]u8) -> u8) -> u8 => g(p)
func first(p: *[2]u8) -> u8 => p[0]

data two: *[2]u8 = [1, 2]

export func k() -> u8 => f2(2, two, first)
```

An annotation or cast to the type parameter gives a concrete value, which is a constant where every type of the class holds it. Only the literal in `s7` needs to fit the class, and the count in `s9` is below the width of no `u8`.

```ents
func s1(comptime T: int, x: T) -> T => x << (7 as T)
func s2(comptime T: int, x: T) -> T => x / (0.5 to T)
func s3(comptime T: int, x: T) -> T {
  let y = x
  y <<= (7 as T)
  return y
}
func s4(comptime T: int, x: T) -> T => x << ((0x100000000:i64) to T)
func s5(comptime T: int, x: T) -> T => x / 0:T
func s6(comptime T: int, x: T) -> T => x / ((0x100000000:i64) to T)
func s7(comptime T: float, x: T) -> T => x / 0
func s8(comptime T: int) -> T => 1 / (0 as T)
func s9(comptime T: int, x: T) -> T => x << (8 as T)
```

```errors
integer literal at the type parameter T: write 0.0
shift count 8 is not below the width of every type T: int may be, which is 8 bits at least
```

A constant shifted by such a count is an `i32` shift, as with any typed count, whatever it is given to: the constant's type is written.

```ents
func bit(comptime T: int, n: T) -> u32 => 1 << n
```

```errors
cannot assign i32 to u32
```

```ents
func bit(comptime T: int, n: T) -> u32 => 1:u32 << n
func own(comptime T: int, n: T) -> T => (1 as T) << n

export func a(n: u8) -> u32 => bit(n) + own(n)

test "a constant shifted by a count of a type parameter" {
  assert a(4) == 32
}
```

An instance of a body refused for a number says it no more.

```ents
func d3(comptime T: int, x: T) -> T => x / 0

export func e(x: i32, y: u8) -> i32 => d3(x) + (d3(y) as i32)
```

```errors
integer '/' by zero: it always traps
```

What the numbers decide is the instance's where a value parameter or a type parameter's size is among them: a length of `12 / (n / 3)`, a `sizeof(T)` in a length, a many-pointer to a `T` moved.

```ents
func a(comptime n: u32, p: *[12 / (n / 3)]u8) -> u32 => p.len
func b(comptime T: type, p: *[sizeof(T)]u8) -> u32 => p.len
func c(comptime T: int, p: [*]T) -> [*]T => p + 1
func g(comptime T: int, comptime n: u32, x: T, p: *[n]u8) -> u8 {
  let z = x + x
  return p[3]
}

data six: *[6]u8 = [1, 2, 3, 4, 5, 6]
data four: *[4]u8 = [1, 2, 3, 4]
data two: *[2]u8 = [1, 2]

export func k(q: [*]u32) -> u32 => a(6, six) + b(u32, four) + (c(q) as u32) + g(1:u32, two) as u32
```

```errors
index 3 out of bounds for *[2]u8, in g(T = u32, n = 2)
```

A value of a type parameter is of no other type, and has no fields, no constructor and no none.

```ents
type Pt = (q: i32, r: i32)
func wide(comptime T: int, x: T) -> u32 => x
func q(comptime T: type, p: T) -> i32 => p.q
func make(comptime T: type, x: i32) -> T => T(x)
func maybe(comptime T: type, p: ?T) -> u32 => 0
```

```errors
cannot assign T to u32
no field 'q' on type T
T is not a struct or tuple type: it has no constructor; to convert a number write x as T
cannot make T optional: only a pointer or a slice has a none
```

A cast of a type parameter of no number class.

```ents
func bits(comptime T: eq, x: T) -> u32 => x as u32
```

```errors
cannot cast T to u32: a type parameter casts to and from a number where it is int or float: declare comptime T: int or comptime T: float
```

A name that only the caller has. A generic body sees its own module.

```ents
func leak(comptime T: type, x: T) -> T {
  let seen = hidden
  return x
}

export func f() -> u32 {
  let hidden: u32 = 1
  return leak(hidden)
}
```

```errors
unknown identifier 'hidden'
```

A type parameter names one class. The classes nest, so classes joined with `+` are told the one that includes the others; `int + float` is no type at all.

```ents
func a(comptime T: int + eq, x: T, y: T) -> bool => x % 2 == y
func b(comptime T: ord + float, x: T) -> T => x
func c(comptime T: int + int, x: T) -> T => x
func d(comptime T: int + float, x: T) -> T => x
```

```errors
a type parameter names one class: write `comptime T: int` (int includes eq)
a type parameter names one class: write `comptime T: float` (float includes ord)
a type parameter names one class: write `comptime T: int`
no type is both int and float
```

A constant that is converted or shifted by has to be right for every type of the class: a float `to T` is in the range of each, and a count is below the least width, however it is computed.

```ents
func big(comptime T: int) -> T => 300.5 to T
func low(comptime T: int, c: bool) -> T => (if c { 1.5 } else { -200.5 }) to T
func half(comptime T: float) -> T => 300.5 to T
func past(comptime T: int, x: T) -> T => x << ((3.0:f64 * 3.0:f64) to T)
func last(comptime T: int, x: T) -> T => x >> 7:T
```

```errors
300.5 is out of the range of i8
-200.5 is out of the range of i8
shift count 9 is not below the width of every type T: int may be, which is 8 bits at least
```

A function has no size, so memory of functions is not viewed, and neither is memory of a `T` that may be one.

```ents
type F = (u32) -> u32
func a(s: []F) -> u32 => s.u32.len
func b(p: *(n: u32, f: F)) -> u32 => p.u32[0]
func c(comptime T: type, s: []T) -> u32 => s.u32.len
func d(s: []*F) -> u32 => s.u32.len
```

```errors
cannot view []F: its elements have no size in memory
cannot view *(n: u32, f: F): its elements have no size in memory
cannot view []T: T may be a function, which has no size in memory: give it a class, as in comptime T: eq
```

`min` and `max` take two values of one type parameter, or one and a constant.

```ents
func a(comptime T: int, x: T, y: u32) -> T => min(x, y)
func b(comptime T: int, comptime U: int, x: T, y: U) -> T => max(y, x)
```

```errors
min: mismatched operands: T and u32 (cast one side explicitly)
max: mismatched operands: T and U (cast one side explicitly)
```

## Where the released compiler is still wrong

A brand of a type parameter says what the parameter is, as a struct with a field of it does.

```ents known-bug=#950
func Num(comptime T: type) -> type => brand T
func plain(comptime T: type, x: Num(T)) -> T => x as T
func f(a: u32) -> u32 => plain(a as Num(u32))
test "the brand's own type" { assert f(7) == 7 }
```

A pointer to a struct may hold an optional of itself, as it is a pointer while it is being resolved too.

```ents known-bug=#921
type Link = *(v: u32, next: ?Link)
func f(p: Link) -> u32 => if let a = p.next { a.v } else { 0 }
```

A length may ask for the size of a type that points back, whichever of the two is declared first.

```ents known-bug=#921
type Buf = (raw: [sizeof(Cell) * 2]u8, used: u32)
type Cell = (v: u8, home: ?*Buf)
test "a cell is a byte and an address" { assert sizeof(Buf) == 14 }
```

A table is indexed by the name of an application whose body is a brand, wherever that name is declared.

```ents known-bug=#921
type Row = [Id]Row
type Line = [Id](next: *Line, n: u32)
type Id = Numbered(u32)
func Numbered(comptime T: type) -> type => brand T
func at(r: Row, i: Id) -> Row => r[i] ?? r
func n(l: Line, i: Id) -> u32 => if let x = l[i] { x.n } else { 0 }
```

Parentheses around the type of a comptime function parameter say nothing, in a function and in a generic type.

```ents known-bug=#948
type Of = ((u32) -> u32)
func apply(comptime f: ((u32) -> u32), x: u32) -> u32 => f(x)
func named(comptime f: Of, x: u32) -> u32 => f(x)
func Tally(comptime K: type, comptime hash: ((K) -> u32)) -> type => (n: [*]mut u32)
func twice(k: u32) -> u32 => k * 2
func f(t: Tally(u32, twice)) -> u32 => 1
test "each calls the function it is given" { assert apply(twice, 4) == 8 && named(twice, 5) == 10 }
```

A division by a zero traps whatever its type is, so it ends its path in the declaration as in each instance.

```ents known-bug=#951
func pick(comptime T: int, a: T) -> T {
  let k: T
  if a > 3 { k = 1 } else { a /= 0:T }
  return k
}
test "only one way goes on" { assert pick(7:u32) == 1 }
```

What a constructor of a generic type is given by place in a literal in memory is stored there, as with a constructor of any struct.

```ents known-bug=#959
func Rows(comptime T: type) -> type => (a: [1][]T)
func by_place(d: u8) -> u8 {
  let x = &Rows(u8)([&[d]])
  return x.a[0][0] ?? 0
}
test "the part is there" { assert by_place(3) == 3 }
```

It is the module that the same struct written out gives.

```ents
type Plain = (a: [1][]u8)
func by_place(d: u8) -> u8 {
  let x = &Plain([&[d]])
  return x.a[0][0] ?? 0
}
func named(d: u8) -> u8 {
  let x = &Rows(u8)(a: [&[d]])
  return x.a[0][0] ?? 0
}
func Rows(comptime T: type) -> type => (a: [1][]T)
test "the part is there" { assert by_place(3) == 3 && named(3) == 3 }
```

## Constants of a type parameter in memory

A constant of a type parameter in a literal in memory has the bytes of its number in the type of each instance.

```ents
func a(comptime T: float, x: T) -> T => (&[2.0:T, x])[0]
func b(comptime T: float) -> []T => &[2.0:T]
func c(comptime T: float) -> T => (&[2.0:T, 0.5])[1]
func d(comptime T: float) -> *T => &(0.1:T)
func e(comptime T: float) -> []T => &[0.1:T; 3]
func f(comptime T: int) -> []T => &[2:T, 7]
func g(comptime T: float) -> *(a: T, b: u8) => &(a: 1.5, b: 2)
func h(comptime T: float) -> []T => &[1.0, 2.0]
func i(comptime T: float) -> [2]T => [0.1, 2.0:T]

test "each instance has its own bytes" {
  assert (&[2.0:f32])[0] == (b(f32)[0] ?? 0.0) && (b(f64)[0] ?? 0.0) == 2.0
  assert c(f32) == 0.5 && c(f64) == 0.5 && a(f32, 1.0) == 2.0 && a(f64, 1.0) == 2.0
  assert d(f32).* == 0.1 && d(f64).* == 0.1 && (e(f64)[2] ?? 0.0) == 0.1
  assert (f(u8)[1] ?? 0) == 7 && (f(i64)[0] ?? 0) == 2
  assert g(f32).a == 1.5 && g(f64).a == 1.5 && g(f64).b == 2
  assert (h(f64)[1] ?? 0.0) == 2.0 && i(f32)[1] == 2.0
}
```

## Rejected at the call, by class

A type argument that is not of the classes its parameter declares, written or inferred. The `int` class excludes ranged and wide integers.

```ents
type Pt = (q: i32, r: i32)
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, x: T) -> T => x + x
func same(comptime T: eq, a: T, b: T) -> bool => a == b

export func f(a: Pt, b: Pt) -> Pt => max(a, b)
export func g(a: u32#8) -> u32#8 => twice(u32#8, a)
export func h(a: u128) -> u128 => twice(a)
export func k(a: bool) -> bool => max(a, a)
export func m(a: (u32, u32)) -> bool => same(a, a)
```

```errors
'max' needs T: ord, and Pt is not ord
'twice' needs T: int, and u32#8 is not int
'twice' needs T: int, and u128 is not int
'max' needs T: ord, and bool is not ord
'same' needs T: eq, and (u32, u32) is not eq
```

A type declared further down is a type argument as any is.

```ents
func Box(comptime T: int) -> type => (v: T)
type B = Box(A)
type A = u32

export func e(b: B) -> u32 => b.v
```

It is checked once it is declared.

```ents
func Box(comptime T: int) -> type => (x: T)
type B = Box(Later)
type Later = bool
```

```errors
'Box' needs T: int, and Later is not int
```

A shift by a count of a type parameter has its value's type, as a shift by any integer count does: a constant shifted takes the type its place gives it, and a value keeps its own; and a terminated array may hold a type parameter.

```ents
func h(comptime T: int, n: T) -> u32 => 1:u32 << n
func b(comptime T: int, n: T) -> T => ((1 as T) << n) + n
func w(comptime T: int, x: u64, n: T) -> u64 => (x << n) + (x << (8 as T))
func z(comptime T: int, p: *[!]T) -> u32 => cstr_len(p)
func o(comptime T: int, n: T, x: u32) -> u32 => x | (1:u32 << n)

export func e(n: u8, x: u64) -> u64 => (h(n) as u64) + (b(n) as u64) + w(x, n) + (o(n, 1) as u64)
```

A value shifted by such a count keeps its type, a narrower one too, and so does a rotation and a shift in place; only an integer is shifted. A value of a type parameter keeps its type too, shifted by a count of any integer type.

```ents
func d(comptime T: int, x: u32, n: T) -> u32 => x << n
func t(comptime T: int, comptime U: int, x: T, n: u32, m: U) -> T => (x << n) >> m
func r(comptime T: int, x: u8, n: T) -> u8 => x <<< n
func q(comptime T: int, v: u64, n: T) -> u64 {
  let w = v
  w <<= n
  return w
}
func b(comptime T: int, n: T, x: bool) -> bool => x <<< n
```

```errors
'<<<' cannot be applied to bool and T: only an integer is shifted
```

What each class takes: every type below is accepted.

```ents
enum Color { Red, Green }
func same(comptime T: eq, a: T, b: T) -> bool => a == b
func less(comptime T: ord, a: T, b: T) -> bool => a < b

export func f(p: *u8, s: []u8, o: ?*u8, c: Color, b: bool, w: u128, r: u32#8, m: [*]u8) -> bool {
  return same(p, p) && same(s, s) && same(o, o) && same(c, c) && same(b, b) && same(w, w) && same(r, r)
    && less(w, w) && less(r, r) && less(m, m) && less(1.5:f32, 2.5)
}
```

A generic calling another passes its classes on.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func clamp(comptime T: eq, x: T, lo: T, hi: T) -> T => max(max(x, lo), hi)
```

```errors
'max' needs T: ord, and T is not ord: declare comptime T: ord
```

A view of memory whose elements may have no size, a write through a view of what may be no number, and a view as such a type.

```ents
func f(comptime T: type, p: *[4]T) -> u8 => p.u8[3]
func g(comptime T: type, p: *[4]T) -> u8 => view(u8, p)[3]
func h(comptime T: ord, p: *mut [4]T) { p.u8[0] = 1 }
func k(comptime T: ord, p: *[8]u8) -> T => view(T, p)[0]
```

```errors
cannot view *[4]T: T may be a function, which has no size in memory: give it a class, as in comptime T: eq
cannot view *[4]T as u8: T may be a function, which has no size in memory: give it a class, as in comptime T: eq
cannot write through const pointer
cannot view memory as T
```

## Rejected in an instance

An instance says only what depends on the numbers it is given (a range, a length, comptime arithmetic), once, in the generic, with the instance after it.

The length of a view is such a number.

```ents
func byte(comptime T: int, p: *[4]T) -> u8 => p.u8[15]

export func a(p: *[4]u16) -> u8 => byte(p)
```

```errors
index 15 out of bounds for *[8]u8, in byte(T = u16)
```

A generic that instantiates itself with a larger type each time. It is stopped once, with one error, by whichever comes first: the nesting, the number of instances one call has led to, or the size of the type.

```ents
func deep(comptime T: type, n: u32) -> u32 => if n == 0 { sizeof(T) } else { deep(*T, n - 1) }

export func f() -> u32 => deep(u8, 3)
```

```errors
too many nested instantiations (64) while instantiating 'deep': deep(T = u8) → deep(T = *u8) → deep(T = **u8) → …
```

```ents
func grow(comptime T: type, n: u32) -> u32 => if n == 0 { sizeof(T) } else { grow(*T, n - 1) + grow([]T, n - 1) }

export func f() -> u32 => grow(u8, 3)
```

```errors
too many instantiations (1000) from one call while instantiating 'grow'
```

```ents
func deep(comptime T: type, x: T) -> u32 => deep((T, T), (x, x))

export func f() -> u32 => deep(u8, 1)
```

```errors
type arguments grow without end while instantiating 'deep'
```

A fixed array for `T` is an element like any other (reference 2.5, Nesting): `[*]T` with `T = [3]i32` is a `[*][3]i32`, rows of three in place, and an instance that reads one as a `T` reads the row.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func get(comptime T: type, v: *Vec(T), i: u32) -> T => v.ptr[i]

export func f(v: *Vec([3]i32)) -> i32 => get(v, 1)[2]
export func g(v: *Vec(u32)) -> u32 => get(v, 1)
```

A constant that wraps for the type an instance is given is that instance's error, and there is nothing to write in the generic that would mend it.

```ents
func less(comptime T: int) -> T => abs(3:T - 5)
func f() -> i32 => less(i32)
func g() -> u8 => less(u8)
```

```errors
-2 does not fit u8: a constant does not wrap, in less(T = u8)
```

A type and a function given for comptime parameters are no values, so they take no registers of the caller: the first `f` has as many as a function may, the second one more.

```ents
func add(comptime T: int, x: T, y: T) -> T => x + y
func f(a: u32, b: u32) -> u32 {
  let fill: [49994]u8 = [0; 49994]
  let x = add(u32, a, 2)
  return a
}
```

```ents
func add(comptime T: int, x: T, y: T) -> T => x + y
func f(a: u32, b: u32) -> u32 {
  let fill: [49995]u8 = [0; 49995]
  let x = add(u32, a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers
```

An error names the types of an instance as what they are: another name that a number has is left out.

```ents
type Metre = u32
func many(comptime T: type, x: T) -> u32 { let a = [x; 40000]  return 1 }
func f(x: Metre) -> u32 => many((a: x, b: x))
```

```errors
, in many(T = (a: u32, b: u32))
```

## Generic types

A generic type is declared like a function whose result is `type` and whose body is a type. It is a declaration of its own kind, with its parameters and its body.

```ents FuncDecl
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)
```

```json ast
{
  "kind": "TypeFuncDecl",
  "ident": "Vec",
  "params": [
    {
      "kind": "Field",
      "comptime": true,
      "ident": "T",
      "type": {
        "kind": "TypeType"
      }
    }
  ],
  "body": {
    "kind": "CompositeType",
    "fields": [
      {
        "kind": "Field",
        "ident": "ptr",
        "type": {
          "kind": "IndexedType",
          "element": {
            "kind": "TypeRef",
            "name": "T"
          },
          "size": null,
          "specifiers": [],
          "mutable": true,
          "manyPointer": true
        }
      },
      {
        "kind": "Field",
        "ident": "len",
        "type": {
          "kind": "PrimitiveType",
          "name": "u32"
        }
      }
    ]
  }
}
```

Applied, it is a type: a name and its arguments.

```ents Type
Vec(u32)
```

```json ast
{
  "kind": "TypeApply",
  "name": "Vec",
  "args": [
    {
      "kind": "PrimitiveType",
      "name": "u32"
    }
  ]
}
```

An argument is any type, another application included, and the application stands wherever a type does: behind a pointer, as the element of a slice, of a many-pointer or of an array, in a struct, on either side of a function type.

```ents Type
*mut Vec(T)
```

```json ast
{
  "kind": "PointerType",
  "pointee": {
    "kind": "TypeApply",
    "name": "Vec",
    "args": [
      {
        "kind": "TypeRef",
        "name": "T"
      }
    ]
  },
  "mutable": true
}
```

```ents Type
?*Vec(u8)
```

```json ast
{
  "kind": "PointerType",
  "pointee": {
    "kind": "TypeApply",
    "name": "Vec",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      }
    ]
  },
  "optional": true
}
```

```ents Type
[]Vec(u8)
```

```json ast
{
  "kind": "IndexedType",
  "element": {
    "kind": "TypeApply",
    "name": "Vec",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      }
    ]
  },
  "size": null,
  "specifiers": []
}
```

```ents Type
[*]mut Pair(u8, u16)
```

```json ast
{
  "kind": "IndexedType",
  "element": {
    "kind": "TypeApply",
    "name": "Pair",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      },
      {
        "kind": "PrimitiveType",
        "name": "u16"
      }
    ]
  },
  "size": null,
  "specifiers": [],
  "mutable": true,
  "manyPointer": true
}
```

```ents Type
[4]Pair(u8, u16)
```

```json ast
{
  "kind": "IndexedType",
  "element": {
    "kind": "TypeApply",
    "name": "Pair",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      },
      {
        "kind": "PrimitiveType",
        "name": "u16"
      }
    ]
  },
  "size": 4,
  "specifiers": []
}
```

```ents Type
Map(K, Vec(V))
```

```json ast
{
  "kind": "TypeApply",
  "name": "Map",
  "args": [
    {
      "kind": "TypeRef",
      "name": "K"
    },
    {
      "kind": "TypeApply",
      "name": "Vec",
      "args": [
        {
          "kind": "TypeRef",
          "name": "V"
        }
      ]
    }
  ]
}
```

```ents Type
(first: Vec(u8), second: u32)
```

```json ast
{
  "kind": "CompositeType",
  "fields": [
    {
      "kind": "Field",
      "ident": "first",
      "type": {
        "kind": "TypeApply",
        "name": "Vec",
        "args": [
          {
            "kind": "PrimitiveType",
            "name": "u8"
          }
        ]
      }
    },
    {
      "kind": "Field",
      "ident": "second",
      "type": {
        "kind": "PrimitiveType",
        "name": "u32"
      }
    }
  ]
}
```

```ents Type
Vec(u8) -> Pair(u8, u8)
```

```json ast
{
  "kind": "FuncType",
  "input": {
    "kind": "TypeApply",
    "name": "Vec",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      }
    ]
  },
  "output": {
    "kind": "TypeApply",
    "name": "Pair",
    "args": [
      {
        "kind": "PrimitiveType",
        "name": "u8"
      },
      {
        "kind": "PrimitiveType",
        "name": "u8"
      }
    ]
  }
}
```

There is no space between the name and the parenthesis: a type can end a line, and the next line can start with a parenthesis.

```ents
func f(v: Vec (u32)) -> u32 => 0
```

```errors
Expected
```

As a call argument it is an expression, a call inside the call, which the checker reads as a type where the parameter is one. So is the type that is called to construct a value.

```ents Expr
first(Vec(u32), Pair(A, B)(1, 2))
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "IdentExpr",
    "name": "first"
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "CallExpr",
        "callee": {
          "kind": "IdentExpr",
          "name": "Vec"
        },
        "args": [
          {
            "kind": "Arg",
            "name": null,
            "value": {
              "kind": "IdentExpr",
              "name": "u32"
            }
          }
        ]
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "CallExpr",
        "callee": {
          "kind": "CallExpr",
          "callee": {
            "kind": "IdentExpr",
            "name": "Pair"
          },
          "args": [
            {
              "kind": "Arg",
              "name": null,
              "value": {
                "kind": "IdentExpr",
                "name": "A"
              }
            },
            {
              "kind": "Arg",
              "name": null,
              "value": {
                "kind": "IdentExpr",
                "name": "B"
              }
            }
          ]
        },
        "args": [
          {
            "kind": "Arg",
            "name": null,
            "value": {
              "kind": "LiteralExpr",
              "value": {
                "kind": "int",
                "value": "1",
                "radix": 10
              }
            }
          },
          {
            "kind": "Arg",
            "name": null,
            "value": {
              "kind": "LiteralExpr",
              "value": {
                "kind": "int",
                "value": "2",
                "radix": 10
              }
            }
          }
        ]
      }
    }
  ]
}
```

### Accepted

A generic type is its body. A struct written out with the same fields, another generic type with the same body and a `type` that names either are the same type, and a generic instantiated for them is one function.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Stack(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
type Bytes = Vec(u8)

func last(comptime T: type, v: *Vec(T)) -> T => v.ptr[v.len - 1]

export func a(v: *Vec(u8)) -> u8 => last(v)
export func b(v: *Stack(u8)) -> u8 => last(v)
export func c(v: *Bytes) -> u8 => last(v)
export func d(v: *(ptr: [*]mut u8, len: u32, cap: u32)) -> u8 => last(u8, v)
```

```ents same-wasm
type Bytes = (ptr: [*]mut u8, len: u32, cap: u32)

func last_u8(v: *Bytes) -> u8 => v.ptr[v.len - 1]

export func a(v: *Bytes) -> u8 => last_u8(v)
export func b(v: *Bytes) -> u8 => last_u8(v)
export func c(v: *Bytes) -> u8 => last_u8(v)
export func d(v: *Bytes) -> u8 => last_u8(v)
```

Declared after its uses, and applied in the body of another.

```ents
export func f(m: *Map(u8, f64), i: u32) -> f64 => m.vals[i].second

func Map(comptime K: type, comptime V: type) -> type => (keys: [*]mut K, vals: [*]mut Pair(K, V), n: u32)
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
```

A type may refer to itself through a `type`, as any type may. The generic type applies nothing here.

```ents
type Node = Link(u32)
func Link(comptime T: type) -> type => (head: T, next: ?*Node)

export func second(n: *Node) -> u32 => if let m = n.next { m.head } else { 0 }
```

So may a generic type itself, directly or through another, through a pointer or a slice: inside its body the same application is the type being made. It costs what the type written out does.

```ents
func List(comptime T: type) -> type => (head: T, next: ?*List(T))
func Even(comptime T: type) -> type => (odd: []Odd(T), v: T)
func Odd(comptime T: type) -> type => (even: ?*Even(T), v: T)

export func third(l: *List(u16)) -> u16 => if let a = l.next { if let b = a.next { b.head } else { 0 } } else { 0 }
export func hop(e: Even(u8)) -> u8 => if let o = e.odd[0] { if let f = o.even { f.v } else { o.v } } else { e.v }
```

```ents same-wasm
type List16 = (head: u16, next: ?*List16)
type Even8 = (odd: []Odd8, v: u8)
type Odd8 = (even: ?*Even8, v: u8)

export func third(l: *List16) -> u16 => if let a = l.next { if let b = a.next { b.head } else { 0 } } else { 0 }
export func hop(e: Even8) -> u8 => if let o = e.odd[0] { if let f = o.even { f.v } else { o.v } } else { e.v }
```

A generic type whose body is a pointer, a slice, an array or an optional is that type, as a `type` that names one is: `.*`, `.len`, indexing, `if let` and `??` see through it.

```ents
func Ref(comptime T: type) -> type => *mut T
func Sl(comptime T: type) -> type => []T
func Four(comptime T: type) -> type => [4]T
func Maybe(comptime T: type) -> type => ?*T

func swap(comptime T: type, a: Ref(T), b: Ref(T)) {
  let t = a.*
  a.* = b.*
  b.* = t
}
func last(comptime T: int, s: Sl(T)) -> T => s[s.len - 1] ?? 0
export func f(a: Ref(u32), b: Ref(u32), s: Sl(i16), x: Four(u8), o: Maybe(u64)) -> u64 {
  swap(a, b)
  return a.* as u64 + last(s) as u64 + x[3] as u64 + (if let q = o { q.* } else { 0 })
}
```

```ents same-wasm
func swap(a: *mut u32, b: *mut u32) {
  let t = a.*
  a.* = b.*
  b.* = t
}
func last(s: []i16) -> i16 => s[s.len - 1] ?? 0
export func f(a: *mut u32, b: *mut u32, s: []i16, x: [4]u8, o: ?*u64) -> u64 {
  swap(a, b)
  return a.* as u64 + last(s) as u64 + x[3] as u64 + (if let q = o { q.* } else { 0 })
}
```

Type parameters are found through a generic type by its body, at any depth, and through two at once.

```ents
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
func Map(comptime K: type, comptime V: type) -> type => (keys: [*]mut K, vals: [*]mut Pair(K, V), n: u32)

func val(comptime K: type, comptime V: type, m: *Map(K, V), i: u32) -> V => m.vals[i].second
func swapped(comptime A: type, comptime B: type, p: Pair(A, B)) -> Pair(B, A) => Pair(B, A)(p.second, p.first)

export func a(m: *Map(u8, f64)) -> f64 => val(m, 2)
export func b(p: (first: i32, second: f32)) -> f32 => swapped(swapped(swapped(p))).first

test "swapped three times is swapped once" {
  assert b((first: 1, second: 2.5)) == 2.5
}
```

A type that is called constructs a value: by position, by name in any order, and with a tuple of types. A type parameter alone is opaque, and constructs nothing (`T is not a struct or tuple type`).

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime T: type) -> type => (q: T, r: T)

func make(comptime T: int, x: T) -> Pair(T) => Pair(T)(x, x + 1)
func named(comptime T: int, x: T) -> Pair(T) => Pair(T)(r: x, q: x + 1)
func over(comptime T: type, space: []mut T) -> Vec(T) => Vec(T)(cap: space.len, ptr: space.ptr, len: 0)
func three(comptime T: type, x: T) -> (T, T, T) => (T, T, T)(x, x, x)

data space = mut [0:u8; 4]

test "constructors" {
  assert make(10:i32).r == 11
  assert make(20:u8).q == 20
  assert named(10:i32).q == 11
  assert over(u8, space).cap == 4
  assert three(7:u32).2 == 7
}
```

In a data literal and in a global's initializer it is data, as the constructor of a `type` is.

```ents
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)

global origin: Pair(i32, f64) = Pair(i32, f64)(1, 2.5)
data table = [Pair(u8, u16)(1, 2), Pair(u8, u16)(3, 4)]

test "data" {
  assert origin.second == 2.5
  assert (table as [*]Pair(u8, u16))[1].second == 4
}
```

A struct type with named fields can be written in place as a type argument, also where it mentions a type parameter of the generic the call is in, which a `type` cannot; a generic type names it too.

```ents
func Named(comptime A: type, comptime B: type) -> type => (name: A, at: B)
type Pt = (q: i32, r: i32)

func pick(comptime T: type, first: bool, a: T, b: T) -> T => if first { a } else { b }
func id(comptime T: type, v: T) -> T => v
func wrap(comptime T: type, x: T) -> u32 => id(Named(T, u8), (name: x, at: 2)).at + id((name: T, at: u8), (name: x, at: 3)).at

export func a(c: bool, n: []u8, p: Pt) -> u32 => pick(Named([]u8, Pt), c, (name: n, at: p), (name: n, at: p)).name.len
export func b() -> u32 => wrap(7:u64)
```

A fixed array for `T` makes `[*]mut T` a table (reference 2.5), whose elements are pointers to rows; a struct with an array field lies in place instead. So a container of rows packed in place is a `Vec` of such a struct: `sizeof(T)` is 12, the stride of `v.ptr` is 12, and growing it copies every row, `len` elements of 12 bytes. It compiles to the same module as the container written out for the struct.

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> u32 {
  top = (top + 7) & 0xFFFFFFF8
  let p = (space as u32) + top
  top += n
  return p
}

func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func vec(comptime T: type, cap: u32) -> *mut Vec(T) {
  let v = alloc(sizeof(Vec(T))) as *mut Vec(T)
  v.* = Vec(T)(alloc(cap * sizeof(T)) as [*]mut T, 0, cap)
  return v
}

func grow(comptime T: type, v: *mut Vec(T)) {
  let moved = alloc(v.cap * 2 * sizeof(T)) as [*]mut T
  moved[0..v.len] = v.ptr[0..v.len]
  v.ptr = moved
  v.cap *= 2
}

func push(comptime T: type, v: *mut Vec(T), x: T) {
  if v.len == v.cap { grow(v) }
  v.ptr[v.len] = x
  v.len += 1
}

func get(comptime T: type, v: *Vec(T), i: u32) -> T => v.ptr[i]

type Cells = (cells: [3]i32)

export func rows(n: i32) -> i32 {
  let v = vec(Cells, 1)
  push(v, Cells([1, 2, 3]))
  push(v, Cells([4, 5, n]))
  push(v, Cells([7, 8, 9]))
  return get(v, 1).cells[2] + get(v, 2).cells[0] + (v.cap as i32)
}

test "rows packed in place" {
  assert rows(6) == 6 + 7 + 4
  assert sizeof(Cells) == 12
  assert sizeof(Vec(Cells)) == 12
}
```

```ents same-wasm
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> u32 {
  top = (top + 7) & 0xFFFFFFF8
  let p = (space as u32) + top
  top += n
  return p
}

type Cells = (cells: [3]i32)
type VecCells = (ptr: [*]mut Cells, len: u32, cap: u32)

func vec_cells(cap: u32) -> *mut VecCells {
  let v = alloc(12) as *mut VecCells
  v.* = VecCells(alloc(cap * 12) as [*]mut Cells, 0, cap)
  return v
}

func grow_cells(v: *mut VecCells) {
  let moved = alloc(v.cap * 2 * 12) as [*]mut Cells
  moved[0..v.len] = v.ptr[0..v.len]
  v.ptr = moved
  v.cap *= 2
}

func push_cells(v: *mut VecCells, x: Cells) {
  if v.len == v.cap { grow_cells(v) }
  v.ptr[v.len] = x
  v.len += 1
}

func get_cells(v: *VecCells, i: u32) -> Cells => v.ptr[i]

export func rows(n: i32) -> i32 {
  let v = vec_cells(1)
  push_cells(v, Cells([1, 2, 3]))
  push_cells(v, Cells([4, 5, n]))
  push_cells(v, Cells([7, 8, 9]))
  return get_cells(v, 1).cells[2] + get_cells(v, 2).cells[0] + (v.cap as i32)
}
```

For the rows' addresses, the element is a pointer: `Vec(*[3]i32)` holds pointers to rows that lie elsewhere, 4 bytes each.

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> u32 {
  top = (top + 7) & 0xFFFFFFF8
  let p = (space as u32) + top
  top += n
  return p
}

func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func vec(comptime T: type, cap: u32) -> *mut Vec(T) {
  let v = alloc(sizeof(Vec(T))) as *mut Vec(T)
  v.* = Vec(T)(alloc(cap * sizeof(T)) as [*]mut T, 0, cap)
  return v
}

func push(comptime T: type, v: *mut Vec(T), x: T) {
  assert v.len < v.cap
  v.ptr[v.len] = x
  v.len += 1
}

func get(comptime T: type, v: *Vec(T), i: u32) -> T => v.ptr[i]

data one: *[3]i32 = [1, 2, 3]
data two: *[3]i32 = [4, 5, 6]

test "pointers to rows" {
  let v = vec(*[3]i32, 2)
  push(v, one)
  push(v, two)
  assert get(v, 1)[2] == 6
  assert get(v, 0) == one
  assert sizeof(*[3]i32) == 4
}
```

An exported generic type gives the host nothing, and one that is never applied is only parsed.

```ents
export func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Unused(comptime T: type) -> type => (t: T, n: Nope)

export func f(a: u32) -> u32 => a + 1
```

```ents same-wasm
export func f(a: u32) -> u32 => a + 1
```

A brand that says nothing of its parameter in what it is of is still another type for each argument, so an index of one pool is not one of another.

```ents
memory 1
func Pool(comptime T: type) -> type => (items: [*]mut T, len: u32)
func Handle(comptime T: type) -> type => brand u32
type Ship = (x: u32, y: u32)

func at(comptime T: type, p: Pool(T), h: Handle(T)) -> T {
  assert h as u32 < p.len
  return p.items[h as u32]
}

data ships = mut [Ship(1, 2), (3, 4)]

export func f(a: u32) -> u32 {
  let pool = Pool(Ship)(ships.ptr, ships.len)
  let one = (a & 1) as Handle(Ship)
  return pool.at(one).x + at(pool, one).y
}
test "a handle of its own pool" { assert f(1) == 7 && f(0) == 3 }
```

A length may ask for the size of a type that has the one being made behind an address alone.

```ents
func Buf(comptime T: type) -> type => (raw: [sizeof(Cell(T)) * 2]u8, used: u32)
func Cell(comptime T: type) -> type => (v: T, home: ?*Buf(T))

export func sizes() -> (u32, u32) => (sizeof(Buf(u8)), sizeof(Buf(f64)))
test "a cell is its value and an address" { assert sizeof(Cell(f64)) == 12 && sizes().1 == 28 }
```

A table's index may be the name of an application whose body is a brand, and the table may name itself, as a slice does.

```ents
func Id(comptime T: type) -> type => brand T
type I = Id(u32)
type Row = [I]Row
type Line = [I](next: *Line, n: u32)
func at(r: Row, i: I) -> Row => r[i] ?? r
func n(l: Line, k: I) -> u32 => if let x = l[k] { x.n } else { 0 }
```

A type may name itself behind an address by way of a generic type that holds it, wherever each of them is declared.

```ents
func Entry(comptime K: type) -> type => (node: Node, key: K)
data leaf: *mut Entry(u32) = mut ((none, 7), 5)
type Node = (kids: ?*Entry(u32), v: u32)
func deep(n: *Node) -> u32 => if let e = n.kids { e.node.v + e.key } else { n.v }
data top: *mut Node = mut (none, 3)
test "a tree" { top.kids = leaf  assert deep(top) == 12 }
```

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime K: type) -> type => (twig: Twig, key: K)
type Twig = (kids: Vec(Pair(u32)), v: u32)
func kids(n: *Twig) -> u32 => n.kids.len
```

An application is the struct that it is, also of another generic type: an optional in it is matched with an optional.

```ents
func A(comptime T: type) -> type => (n: u32, x: ?*T)
func B(comptime T: type) -> type => (n: u32, x: ?*T)
func size(comptime T: type, a: A(T)) -> u32 => a.n + sizeof(T)
func f(a: B(u16)) -> u32 => size(a)
test "a struct is known by its fields" { assert f((3, none)) == 5 }
```

A `def`, `data` or function that the body of a generic type names is what it is anywhere else, also where the body is the first to ask for it: it may use a generic type itself.

```ents
func Two(comptime T: type) -> type => [2]T
def size = sizeof(Two(u8))
data wide = mut [sizeof(Two(u16)), 5:u32, 6]
def most = size * 2
func Ring(comptime T: type) -> type => (last: Two(T), at: u32#most, v: [most]T, w: [wide.len]T)
func push(comptime T: type, r: *mut Ring(T), x: T) { r.v[r.at] = x }
data ring: *mut Ring(u8) = mut ([1, 2], 3, [0; most], [7, 8, 9])
test "a ring" {
  ring.push(4)
  assert ring.v[3] == 4 && ring.w[2] == 9 && wide[0] == 4
}
```

```ents
func Two(comptime T: type) -> type => [2]T
func sum(p: *Two(u8)) -> u32 => (p[0] as u32) + p[1]
func Box(comptime K: type, comptime f: (*Two(K)) -> u32) -> type => (key: K, two: Two(K))
func Arr(comptime T: type) -> type => (box: Box(T, sum), more: Two(T))
func f(p: *Arr(u8)) -> u32 => p.more[1]
data arr: *Arr(u8) = ((1, [2, 3]), [4, 5])
test "a function" { assert f(arr) == 5 }
```

### Rejected where it is declared

Each of these is one mistake and one error.

A parameter that is not comptime, and no parameters at all.

```ents
func Vec(comptime T: type, n: u32) -> type => (T, u32)

func f(v: Vec(u32)) -> u32 => 0
```

```errors
generic type 'Vec' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)
```

```ents
func Unit() -> type => u32
```

```errors
generic type 'Unit' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)
```

A block body. The body of a generic type is one type.

```ents
func Vec(comptime T: type) -> type { }
```

```errors
Expected "=>"
```

A generic type that applies itself, or two that apply each other, to a type made of their parameters: one error for the round. Applying them would make a new type at every level.

```ents
func List(comptime T: type) -> type => (head: T, next: ?*List(*T))

func f(a: *List(u32), b: *List(u8)) -> u32 => 0
```

```errors
generic type 'List' refers to itself with a type argument that grows, List(*T): applying it would never end
```

```ents
func A(comptime T: type) -> type => (x: T, b: *B([]T))
func B(comptime T: type) -> type => (y: T, a: *A(T))

func f(a: *A(u32), b: *B(u8)) -> u32 => 0
```

```errors
generic type 'A' refers to itself with a type argument that grows, B([]T): applying it would never end
```

One that holds itself, not through a pointer or a slice, has no size, whatever its arguments are: one error, where it is declared.

```ents
func List(comptime T: type) -> type => (head: T, next: List(T))

func f(a: *List(u32), b: *List(u8)) -> u32 => 0
```

```errors
generic type 'List' contains itself: a type can only refer to itself through a pointer or a slice
```

A type parameter that is applied, in a generic type and in a generic function.

```ents
func Bad(comptime F: type) -> type => (x: F(u32))
```

```errors
a type parameter cannot be applied
```

```ents
func bad(comptime F: type, x: F(u32)) -> u32 => 0

func f() -> u32 => bad(u32, 1)
```

```errors
a type parameter cannot be applied
```

A type parameter declared twice, or named like a type of the module.

```ents
func Two(comptime A: type, comptime A: type) -> type => (A, A)
```

```errors
type parameter 'A' is declared twice
```

```ents
type Pt = (q: i32, r: i32)
func Two(comptime Pt: type) -> type => (Pt, Pt)
```

```errors
type parameter 'Pt' has the name of a type declared in this module
```

A name that a `type` or another generic type has: the one declared second is refused, as for every capitalised name of a module, and the first stands.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
type Vec = (a: u32)

func f(v: *Vec(u32), w: Vec) -> u32 => v.len
```

```errors
'Vec' is already declared (first declared at 1:6)
```

What the second would have made is refused with it, and says nothing more.

```ents
type Box = (a: u32)
func Box(comptime T: type) -> type => (a: T)

func f() -> u32 {
  let b = Box(u32)(1)
  return b.a + Box(u8)(2).a
}
```

```errors
'Box' is already declared (first declared at 1:6)
```

Inside a test.

```ents
test "t" {
  func Two(comptime T: type) -> type => (T, T)
  let v: Two(u32) = (1, 2)
  assert v.0 == 1
}
```

```errors
a generic type is declared at module level, not inside a test
```

A type that contains itself is the one error, wherever a generic type holds it.

```ents
type A = (a: A, b: u32)
func G(comptime T: type) -> type => (kids: []G(T), pairs: [][2]G(T), a: A)
func f(x: *G(u32)) -> u32 => 1
```

```errors
type 'A' contains itself
```

### Rejected where it is applied

Without its arguments.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(v: *Vec) -> u32 => 0
```

```errors
'Vec' is a generic type: write Vec(T)
```

With the wrong number of them.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(v: *Vec(u32, u8)) -> u32 => 0
```

```errors
Vec expects 1 type argument, got 2
```

A type that is not generic, and a name that is no type.

```ents
type Point = (x: i32, y: i32)

func f(v: *Point(u32)) -> u32 => 0
```

```errors
'Point' is not a generic type
```

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(v: *Vex(u32)) -> u32 => 0
```

```errors
unknown generic type 'Vex' — did you mean 'Vec'?
```

In the declaration of a generic function these are found where it is declared, once, whatever its calls are.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func last(comptime T: type, v: *Vec(T, T)) -> T => v.ptr[v.len - 1]

export func a(v: *Vec(u8)) -> u8 => last(v)
export func b(v: *Vec(u16)) -> u16 => last(u16, v)
```

```errors
Vec expects 1 type argument, got 2
```

Different arguments are different types.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(a: *Vec(u8)) -> u32 {
  let b: *Vec(u32) = a
  return b.len
}
```

```errors
cannot assign *Vec(u8) to *Vec(u32)
```

A type parameter that the generic type has no field of cannot be found through it.

```ents
func Tagged(comptime T: type) -> type => (id: u32)
func tag(comptime T: type, t: Tagged(T)) -> u32 => t.id + sizeof(T)

func f(t: Tagged(u8)) -> u32 => tag(t)
```

```errors
cannot infer T for 'tag': 'Tagged(T)' does not use T in its fields; write the type argument
```

Where a value is expected: applied, it is a type; called without its type arguments, it is not yet one.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f() -> u32 {
  let v = Vec(u32)
  return 0
}
```

```errors
'Vec(u32)' is a type; a type can only be passed for a comptime parameter
```

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(p: [*]mut u32) -> u32 {
  let v = Vec(p, 0, 4)
  return 0
}
```

```errors
'Vec' is a generic type: write Vec(T)
```

The arguments of a constructor are checked as those of any constructor, and a field is given once.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(p: [*]mut u32) -> u32 => Vec(u32)(p, 0).len
```

```errors
Vec(u32) expects 3 fields, got 2: no value for cap
```

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

func f(p: [*]mut u32) -> u32 => Vec(u32)(ptr: p, len: 0, ptr: p).len
```

```errors
Vec(u32): field 'ptr' is given twice
```

A brand made for another type.

```ents
func Pool(comptime T: type) -> type => (items: [*]mut T, len: u32)
func Handle(comptime T: type) -> type => brand u32
type Ship = (x: u32, y: u32)
type Rock = (x: u32, y: u32, z: u32)

func at(comptime T: type, p: Pool(T), h: Handle(T)) -> T => p.items[h as u32]

func f(ships: Pool(Ship), rock: Handle(Rock)) -> u32 => ships.at(rock).x
```

```errors
argument 1: cannot assign Handle(Rock) to Handle(Ship)
```

A length that asks for the size of the type it is a part of, through another, has none to give.

```ents
func Head(comptime T: type) -> type => (raw: [sizeof(Whole(T))]u8)
func Whole(comptime T: type) -> type => (head: Head(T), v: T)

func f(w: Whole(u32)) -> u32 => w.v
```

```errors
sizeof: cannot compute size of dynamically sized type, in Head(u32)
```

A length that the declaration writes names no global, wherever the type is applied. In the body of a function the length of a global is a constant ([values](values.md)), and it is one in an argument written there.

```ents
global g = [1:u32, 2]
func Row(comptime T: type) -> type => [g.len]T
type R = Row(u8)
func a(p: *Row(u16)) -> u32 => 1
func b() -> u32 => sizeof(Row(u32))
def size = sizeof(Row(u64))
```

```errors
array length must be a compile-time constant, in Row(u8)
array length must be a compile-time constant, in Row(u16)
array length must be a compile-time constant, in Row(u64)
array length must be a compile-time constant, in Row(u32)
```

What a terminated array is of is looked at once the types are known, and what is wrong is of the application all the same.

```ents
func End(comptime T: type) -> type => (at: *[!]T)
type Bad = End(Later)
type Later = (x: u32)
func a(p: *End(f32)) -> u32 => 1
```

```errors
*[!]Later: the elements of a terminated array are integers or pointers, which end it where they are zero, in End(Later)
*[!]f32: the elements of a terminated array are integers or pointers, which end it where they are zero, in End(f32)
```

What is wrong with the type that a literal is given is said where a pointer is laid out for the literal too, which asks for the type first.

```ents
type P = (v: u32, at: u32)
func Row(comptime T: type, comptime n: u32) -> type => (v: T, at: u32#n)
data one: *P = ((v: 1, at: 0): Row(u8, 0))
data two: *[2]*P = [&((v: 1, at: 0): Row(u16, 0)), &(v: 1, at: 1)]
func f() -> u32 {
  let p: *P = &((v: 1, at: 0): Row(u32, 0))
  return p.v
}
```

```errors
range bound must be at least 1: u32#0 has no values, in Row(u8, 0)
range bound must be at least 1: u32#0 has no values, in Row(u16, 0)
range bound must be at least 1: u32#0 has no values, in Row(u32, 0)
```

The type is written as it is in the body, with what each parameter is given: a number with its type. A field that has a parameter's name is not one.

```ents
func End(comptime n: u32) -> type => (at: *[!][n + 1]u8)
func Through(comptime k: u32) -> type => (v: *End(k * 2))
func Few(comptime T: type, comptime n: u32) -> type => (v: [n]T)
func Many(comptime T: type, comptime n: u32) -> type => (v: []Few(T, n), w: [](n: [n]u8, m: [n * 2]T))
func a(p: *End(3)) -> u32 => 1
func b(p: *Through(3)) -> u32 => 1
func c(p: *Many(u16, 0)) -> u32 => 1
```

```errors
*[!][3:u32 + 1]u8: the elements of a terminated array are integers or pointers, which end it where they are zero, in End(3)
*[!][6:u32 + 1]u8: the elements of a terminated array are integers or pointers, which end it where they are zero, in End(6)
[]Few(u16, 0:u32) is a sequence in memory of Few(u16, 0), which has no size: its elements would have no addresses of their own, in Many(u16, 0)
[](n: [0:u32]u8, m: [0:u32 * 2]u16) is a sequence in memory of (n: [0]u8, m: [0]u16), which has no size: its elements would have no addresses of their own, in Many(u16, 0)
```

What is wrong in a `def` is the `def`'s, also where a type's length is the first to read it.

```ents
def small = 300:u8
func Row(comptime T: type) -> type => [small]T
func use(comptime h: (*[small]u8) -> u8) -> u32 => 1
func a() -> u32 => sizeof(Row(u8))
```

```errors
cannot assign int(300) to u8
```

It says so once, whatever else the type waits for.

```ents
func Two(comptime T: type) -> type => [2]T
func Arr(comptime T: type) -> type => (a: Two(T), b: [size]T, c: [table.len]T)
def small = nope + 1
def size = small * 2
data table = [small, 2]
func f(p: *Arr(u8)) -> u32 => 1
```

```errors
unknown identifier 'nope'
```

It sees what its module declares, and nothing of the type or of the signature that asks for it.

```ents
func Arr(comptime T: type) -> type => [size]T
def size = sizeof(T)
def count = n + 1
func f(n: u32, p: *Arr(u8), q: *[count]u8) -> u32 => n
```

```errors
unknown type 'T'
unknown identifier 'n'
```

A type whose size it asks for, and that has it as a length, has none.

```ents
func Two(comptime T: type) -> type => [2]T
func Arr(comptime T: type) -> type => (a: Two(T), b: [size]T)
def size = sizeof(Arr(u8))
func f(p: *Arr(u16)) -> u32 => 1
```

```errors
unknown identifier 'size', in Arr(u8)
```

An application that is refused is said once, and nothing more of what else uses it:

```ents
func Huge(comptime T: type) -> type => [1073741824]T
func a() -> u32 => sizeof(Huge(u32))
func b(p: *u32) -> *Huge(u32) => (p as u32) as *Huge(u32)
func size(comptime T: type, x: T) -> u32 => sizeof(Huge(T))
func c() -> u32 => size(1:u32) + sizeof(Huge(u32))
```

```errors
array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32)
```

## Comptime function parameters

A comptime parameter of a function type is a field with `comptime` set, like a type parameter.

```ents FuncDecl
func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
```

```json ast
{
  "kind": "FuncDecl",
  "ident": "apply",
  "signature": {
    "kind": "FuncSignature",
    "input": {
      "kind": "CompositeType",
      "fields": [
        {
          "kind": "Field",
          "comptime": true,
          "ident": "f",
          "type": {
            "kind": "FuncType",
            "input": {
              "kind": "CompositeType",
              "fields": [
                {
                  "kind": "Field",
                  "ident": null,
                  "type": {
                    "kind": "PrimitiveType",
                    "name": "u32"
                  }
                }
              ]
            },
            "output": {
              "kind": "PrimitiveType",
              "name": "u32"
            }
          }
        },
        {
          "kind": "Field",
          "ident": "x",
          "type": {
            "kind": "PrimitiveType",
            "name": "u32"
          }
        }
      ]
    },
    "output": {
      "kind": "PrimitiveType",
      "name": "u32"
    }
  },
  "body": {
    "kind": "ArrowBody",
    "expr": {
      "kind": "CallExpr",
      "callee": {
        "kind": "IdentExpr",
        "name": "f"
      },
      "args": [
        {
          "kind": "Arg",
          "name": null,
          "value": {
            "kind": "IdentExpr",
            "name": "x"
          }
        }
      ]
    }
  }
}
```

### Accepted

A call of the parameter is a direct call of the function it was given. Each function makes its own instance, and the module is the one with the copies written out.

```ents
func apply(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(f(x))
func inc(x: u32) -> u32 => x + 1
func dec(x: u32) -> u32 => x - 1

export func up(x: u32) -> u32 => apply(inc, x)
export func down(x: u32) -> u32 => apply(u32, dec, x)

test "twice" {
  assert up(5) == 7
  assert down(5) == 3
}
```

```ents same-wasm
func apply_dec(x: u32) -> u32 => dec(dec(x))
func apply_inc(x: u32) -> u32 => inc(inc(x))
func inc(x: u32) -> u32 => x + 1
func dec(x: u32) -> u32 => x - 1

export func up(x: u32) -> u32 => apply_inc(x)
export func down(x: u32) -> u32 => apply_dec(x)
```

Passed on to another generic, by its parameter's name.

```ents
func each(comptime T: type, xs: []T, comptime f: (T) -> T) -> T => f(xs.ptr[0])
func both(comptime T: int, xs: []T, comptime g: (T) -> T) -> T => each(xs, g) + each(T, xs, g)
func inc(x: u32) -> u32 => x + 1

data nums = [10:u32, 20]

test "passed on" {
  assert both(nums, inc) == 22
}
```

By a name for its type, passed on from a nested function and a deferred call, as a receiver, and to an inline generic.

```ents
type Step = (i32) -> i32
func later(comptime f: Step, x: i32) -> i32 {
  func once(y: i32) -> i32 => f(y) + x
  defer f(x)
  return once(f(x))
}
func inc i32 -> i32 => 1
func dbl(x: i32) -> i32 => x * 2
func start(comptime f: () -> i32) -> i32 => f()
func seven() -> i32 => 7
func pair(comptime T: type, comptime f: (T) -> (T, T), x: T) -> (T, T) => f(x)
func split(x: i32) -> (i32, i32) => (x / 2, x - x / 2)
inline func put(comptime f: Step, x: i32) -> i32 => f(x + 1)

test "functions given" {
  assert later(dbl, 3) == 15
  assert later(inc, 3) == 4
  assert seven.start() == 7
  assert start(seven) == 7
  let (a, b) = 7.pair(split)
  assert a * 10 + b == 34
  assert put(dbl, 4) == 10
  assert 4.later(dbl) == 20
}
```

An imported function, and a generic with no type parameter at all.

```ents
import "env" "before" func before(a: i32, b: i32) -> bool

func first(comptime cmp: (i32, i32) -> bool, a: i32, b: i32) -> i32 => if cmp(a, b) { a } else { b }

export func f(a: i32, b: i32) -> i32 => first(before, a, b)
```

A type made with functions is one with the plain struct that it is, and is compared as it.

```ents
func hash(x: u32) -> u32 => x
func Set(comptime K: type, comptime h: (K) -> u32) -> type => (n: u32, k: ?*K)
type Plain = (n: u32, k: ?*u32)
func same(a: *Set(u32, hash), b: *Plain) -> bool => a == b
```

### Rejected

An argument that is not the name of a function: a value, an expression, a generic.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }

func f(xs: []mut i32) { sort(i32, xs, 5) }
```

```errors
argument 3 of 'sort' must be the name of a function: before is a comptime function parameter
```

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }
func less(comptime T: ord, a: T, b: T) -> bool => a < b

func f(xs: []mut i32) { sort(xs, less) }
```

```errors
argument 2 of 'sort' must be the name of a function: before is a comptime function parameter
```

A function declared in a function or in a test: a nested function can only be called.

```ents
func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)

export func go(x: u32) -> u32 {
  func inc(y: u32) -> u32 => y + 1
  return apply(inc, x)
}
```

```errors
argument 1 of 'apply' must be a function declared at module level: 'inc' is declared in a function
```

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }
data space = mut [0:u8; 64]

test "t" {
  func by_low_bits(a: i32, b: i32) -> bool => (a & 7) < (b & 7)
  sort((space as [*]mut i32)[0..4], by_low_bits)
}
```

```errors
argument 2 of 'sort' must be a function declared at module level: 'by_low_bits' is declared in a test
```

A function of another signature.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }
func inc(x: u32) -> u32 => x + 1

func f(xs: []mut i32) { sort(xs, inc) }
```

```errors
'inc' is (u32) -> u32, but 'sort' needs before: (i32, i32) -> bool
```

Parentheses around the function type say nothing, written there or where a name for it is declared. The released compiler refuses it as no function type (#948).

```ents known-bug=#948
type Step = ((i32) -> i32)
func dbl(x: i32) -> i32 => x * 2
func once(comptime f: ((i32) -> i32), x: i32) -> i32 => f(x)
func twice(comptime f: Step, x: i32) -> i32 => once(f, f(x))

test "given" {
  assert twice(dbl, 3) == 12
}
```

The parameter's type by a name for a function type: a `type`, declared before or after, or an applied generic type.

```ents
func pick(a: i32, b: i32, comptime before: Cmp) -> i32 => if before(a, b) { a } else { b }
func twice(comptime T: type, comptime f: Fn(T), x: T) -> T => f(f(x))
type Cmp = (i32, i32) -> bool
func Fn(comptime T: type) -> type => (T) -> T

func lt(a: i32, b: i32) -> bool => a < b
func inc(x: u32) -> u32 => x + 1

test "a named function type" {
  assert pick(3, 9, lt) == 3
  assert twice(inc, 5) == 7
}
```

A function that lists a struct's fields as its results is one that returns the struct; results without the fields' names are not.

```ents
func Acc(comptime T: type) -> type => (sum: T, n: u32)
func step(comptime T: type, comptime f: (Acc(T), T) -> Acc(T), a: Acc(T), x: T) -> Acc(T) => f(a, x)
func add(a: Acc(f64), x: f64) -> (sum: f64, n: u32) => (a.sum + x, a.n + 1)

export func one(x: f64) -> u32 => step(add, Acc(f64)(0.0, 0), x).n

test "the listed results are the struct" {
  assert one(2.5) == 1
}
```

```ents
func Acc(comptime T: type) -> type => (sum: T, n: u32)
func step(comptime T: type, comptime f: (Acc(T), T) -> Acc(T), a: Acc(T), x: T) -> Acc(T) => f(a, x)
func add(a: Acc(f64), x: f64) -> (f64, u32) => (a.sum + x, a.n + 1)

func one(x: f64) -> u32 => step(add, Acc(f64)(0.0, 0), x).n
```

```errors
'add' is (Acc(f64), f64) -> (f64, u32), but 'step' needs f: (Acc(f64), f64) -> Acc(f64)
```

The parameter used as a value.

```ents
func keep(comptime T: type, x: T, comptime f: (T) -> T) -> T {
  let g = f
  return f(x)
}
func inc(x: u32) -> u32 => x + 1

export func a() -> u32 => keep(1:u32, inc)
```

```errors
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
```

A parameter of the same name.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool, before: u32) { }
```

```errors
parameter 'before' is declared twice
```

Too few arguments for a generic that has no type parameter to leave out.

```ents
func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
func inc(x: u32) -> u32 => x + 1

func g() -> u32 => apply(inc)
```

```errors
'apply' expects 2 arguments, got 1
```

What is no function of the module, a function of another signature, and calls with too many or too few arguments.

```ents
global g: u32 = 1
def seven = 7
func inc(x: u32) -> u32 => x + 1
func add(x: u32, y: u32) -> u32 => x + y
func only(comptime f: (u32) -> u32) -> u32 => f(1)
func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
func map(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(x)
func each(x: u32, comptime f: (u32) -> u32) -> u32 => f(x)

func named() -> u32 => apply(nope, 1) + apply(g, 1) + apply(seven, 1) + apply(sqrt, 1) + apply(u32, 1)
func called() -> u32 => apply(inc(1), 1) + only(only)
func signed(x: u32) -> u32 => apply(add, 1) + map(add, 1) + x.each(add) + map(u64, inc, 1)
func counted(x: u32) -> u32 => apply(inc, 1, 2) + only() + only(inc, 1) + map(inc) + x.each()
func typed() -> u32 => apply(inc, true) + map(inc, true) + map(f: inc, 1)
```

```errors
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'apply' must be the name of a function: f is a comptime function parameter
argument 1 of 'only' must be the name of a function: f is a comptime function parameter
'add' is (u32, u32) -> u32, but 'apply' needs f: (u32) -> u32
'add' is (u32, u32) -> u32, but 'map' needs f: (u32) -> u32
'add' is (u32, u32) -> u32, but 'each' needs f: (u32) -> u32
'inc' is (u32) -> u32, but 'map' needs f: (u64) -> u64
'apply' expects 2 arguments, got 3
'only' expects 1 argument, got 0
'only' expects 1 argument, got 2
'map' expects 2 arguments, or 3 with its type argument written; got 1
'each' expects 1 argument after the receiver, got 0
argument 2: cannot assign bool to u32
argument 2: cannot assign bool to u32
'map' takes positional arguments
```

The parameter in the body: a call of it is checked as any call, its name is no value, and nothing else can have it.

```ents
func called(comptime f: (i32) -> i32, x: i32) -> i32 => f(true) + f(x, 2) + f() + x.f(1) + f(a: 2)
func used(comptime f: (i32) -> i32, x: i32) -> i32 => -f + f[0] + (f as i32) + (f == f) + f.x
func held(comptime f: (i32) -> i32, p: *mut i32) {
  let y = [f, f]
  p.* = f
  f
  defer f
  if f { }
}
func hidden(comptime f: (i32) -> i32, x: i32) -> i32 {
  let f = 1
  return f
}
func nested(comptime f: (i32) -> i32, x: i32) -> i32 {
  func f(y: i32) -> i32 => y
  return f(x)
}
func assigned(comptime f: (i32) -> i32) { f = 3 }
func capital(comptime Before: (i32) -> i32) { }
func twice(comptime f: (i32) -> i32, comptime f: (i32) -> i32) { }
func near(comptime fun: (i32) -> i32) -> i32 => fan(2)
func unknown(comptime f: (Nope) -> u32, x: i32) -> bool => f(1) == 2
```

```errors
a comptime function parameter's name starts with a lower-case letter: write 'comptime before: (i32) -> i32'
parameter 'f' is declared twice
parameter 'f' is declared twice
argument 1: cannot assign bool to i32
'f' expected 1 argument, got 2
'f' expected 1 argument, got 0
'f' expected 0 arguments after the receiver, got 1
'f' takes positional arguments
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
defer takes a call: defer f(x)
'f' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter
'f' is already declared in this scope (first declared at 10:22)
'f' is already declared: a nested function cannot reuse the name of a parameter (first declared at 14:22)
cannot assign to 'f': it is not a variable
unknown identifier 'fan' — did you mean 'fun'?
unknown type 'Nope'
```

An inline generic that calls itself is refused as it is written, once, whether or not anything calls it. A function that calls itself through one that it is given to is refused too.

```ents
inline func again(comptime T: type, x: T) -> T => again(x)
inline func ping(comptime T: type, x: T) -> T => pong(x)
inline func pong(comptime T: type, x: T) -> T => ping(x)
inline func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
inline func given(x: u32) -> u32 => apply(given, x)
inline func inc(x: u32) -> u32 => apply(add, x)
func add(x: u32) -> u32 => x + 1
export func go(x: u32) -> u32 => again(x) + apply(inc, x)
```

```errors
inline 'again' calls itself: its body would be put in at its own calls without end; declare it without inline
inline 'ping' calls itself through 'pong': its body would be put in at its own calls without end; declare it without inline
inline 'given' calls itself through 'apply': its body would be put in at its own calls without end; declare it without inline
```

## Method calls

`x.f(a)` is the call `f(x, a)` where `x` has no member `f`. Nothing in the syntax is new: it parses as a call of a member, and the checker decides what it is.

```ents Expr
v.push(u32, 7)
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "MemberExpr",
    "object": {
      "kind": "IdentExpr",
      "name": "v"
    },
    "member": {
      "kind": "field",
      "name": "push"
    }
  },
  "args": [
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "IdentExpr",
        "name": "u32"
      }
    },
    {
      "kind": "Arg",
      "name": null,
      "value": {
        "kind": "LiteralExpr",
        "value": {
          "kind": "int",
          "value": "7",
          "radix": 10
        }
      }
    }
  ]
}
```

A member whose name only starts like a primitive type is a field or a method. A member's name is a whole identifier, so `p.u32_1` is a member called `u32_1`; only a name that is a primitive type's and nothing more is a type view. A `-` after one is a subtraction, written with spaces as the formatter prints it.

```ents Expr
v.u32s()
```

```json ast
{
  "kind": "CallExpr",
  "callee": {
    "kind": "MemberExpr",
    "object": {
      "kind": "IdentExpr",
      "name": "v"
    },
    "member": {
      "kind": "field",
      "name": "u32s"
    }
  },
  "args": []
}
```

```ents Expr
p.u32_1
```

```json ast
{
  "kind": "MemberExpr",
  "object": {
    "kind": "IdentExpr",
    "name": "p"
  },
  "member": {
    "kind": "field",
    "name": "u32_1"
  }
}
```

```ents Expr
p.u32 - 1
```

```json ast
{
  "kind": "BinaryExpr",
  "op": "-",
  "left": {
    "kind": "MemberExpr",
    "object": {
      "kind": "IdentExpr",
      "name": "p"
    },
    "member": {
      "kind": "type",
      "type": {
        "kind": "PrimitiveType",
        "name": "u32"
      }
    }
  },
  "right": {
    "kind": "LiteralExpr",
    "value": {
      "kind": "int",
      "value": "1",
      "radix": 10
    }
  }
}
```

### Accepted

The receiver is the first argument that is not a comptime one. It decides the type parameters as an argument does, with the others given for them, type arguments are written after it, and calls chain from left to right.

```ents
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func push(comptime T: type, v: *mut Vec(T), x: T) {
  v.ptr[v.len] = x
  v.len += 1
}
func get(comptime T: type, v: *Vec(T), i: u32) -> T => v.ptr[i]
func items(comptime T: type, v: *Vec(T)) -> []T => v.ptr[0..v.len]
func total(comptime T: int, xs: []T) -> T {
  let sum: T = 0
  for x in xs {
    sum += x
  }
  return sum
}
func double(n: u64) -> u64 => n * 2

data room = mut [0:u64; 8]
data header = mut [0:u8; 12]

test "a vector through method calls" {
  let v = header as *mut Vec(u64)
  v.* = Vec(u64)(room as [*]mut u64, 0, 8)
  v.push(40)
  v.push(u64, 2)
  assert v.get(1) == 2
  assert v.get(u64, 0) == 40
  assert v.items().total() == 42
  assert v.items().total().double().double() == 168
}
```

The same module written with plain calls.

```ents
func hash(k: u32) -> u32 => k * 31
func mix(a: u32, b: u32) -> u32 => (a ^ b) * 17
func pick(comptime T: type, a: T, b: T, first: bool) -> T => if first { a } else { b }

export func f(a: u32, b: u32) -> u32 => a.hash().mix(b.hash()).pick(b, a > b).max(7)
```

```ents same-wasm
func hash(k: u32) -> u32 => k * 31
func mix(a: u32, b: u32) -> u32 => (a ^ b) * 17
func pick(comptime T: type, a: T, b: T, first: bool) -> T => if first { a } else { b }

export func f(a: u32, b: u32) -> u32 => max(pick(mix(hash(a), hash(b)), b, a > b), 7)
```

A comptime function parameter is written in either form, before the receiver's parameter or after it.

```ents
func first(comptime T: type, comptime before: (T, T) -> bool, xs: []T) -> T => if before(xs.ptr[0], xs.ptr[1]) { xs.ptr[0] } else { xs.ptr[1] }
func best(comptime T: type, xs: []T, comptime before: (T, T) -> bool) -> T => if xs.ptr[0].before(xs.ptr[1]) { xs.ptr[0] } else { xs.ptr[1] }
func less(a: u8, b: u8) -> bool => a < b

data pair = [9:u8, 4]

test "a function given after the receiver" {
  assert pair.first(less) == 4
  assert pair.first(u8, less) == 4
  assert pair.best(less) == 4
  assert pair.best(u8, less) == 4
}
```

Members win over functions: a field, also through a pointer, and what a slice, an array and a pointer have built in.

```ents
type Box = (size: u32, n: u32)

func size(b: Box) -> u32 => 99
func n(b: *Box) -> u32 => 98
func len(xs: []u8) -> u32 => 97

func through(b: *Box) -> u32 => b.n + n(b)                  // the field, then the function
func of(xs: []u8) -> u32 => xs.len + len(xs)   // a slice has .len

data four = [1:u8, 2, 3, 4]
data space = mut [0:u8; 8]

test "the member is the member" {
  let b = Box(5, 6)
  assert b.size == 5
  assert size(b) == 99
  let p = space as *mut Box
  p.* = b
  assert through(p) == 6 + 98
  assert four.len == 4
  assert of("abc") == 3 + 97
}
```

The receiver gets the conversions any argument gets: a narrower number is widened, `*mut` is passed for `*`, and an array pointer for a slice.

```ents
func wide(n: u64) -> u64 => n + 1
func count(xs: []u8) -> u32 => xs.len
func first(p: *u32) -> u32 => p.*

data four = [1:u8, 2, 3, 4]
data cell = mut [7:u32]

test "a receiver is converted like an argument" {
  let small: u8 = 255
  assert small.wide() == 256
  assert four.count() == 4
  assert "ab".count() == 2
  let p = &cell[0]
  assert p.first() == 7
}
```

A builtin is called the same way, unless the program declares the name.

```ents
func abs(x: i32) -> i32 => 1

export func a(x: f64) -> f64 => x.sqrt().max(1.5).floor()
export func b(x: i64, y: u8) -> u8 => x.clz().max(y)
export func c(x: i32) -> i32 => x.abs()

test "builtins with a receiver" {
  assert a(16.0) == 4.0
  assert a(1.0) == 1.0
  assert b(1, 3) == 63
  assert c(-5) == 1
}
```

A receiver that is written out has the names of the parameter's fields, as a method call of a plain function gives it: they do not depend on the type arguments.

```ents
func with(comptime T: type, p: (hi: u32, x: i8, y: u16), w: T) -> u32 => p.hi + sizeof(T)
func first(comptime T: eq, ps: [2](x: u32, y: T)) -> u32 => ps[0].x
func apply(comptime f: (u32) -> u32, p: (a: u8, b: u32)) -> u32 => f(p.b) + p.a
func inc(x: u32) -> u32 => x + 1

func a(c: bool) -> u32 => if c { (1:u32, 1, 1) } else { (x: 9:i8, y: 0:u16, hi: 5:u32) }.with(u16, 8)
func b(n: u32) -> u32 => [(n, y: 1.0:f32), (y: 2.0:f32, x: 7)].first(f32)
func c(c: bool) -> u32 => if c { (1, b: 2) } else { (b: 20, a: 10) }.apply(inc)

test "the fields are found by their names" {
  assert a(true) == 3 && a(false) == 7
  assert b(6) == 6
  assert c(true) == 4 && c(false) == 31
}
```

### Rejected

A value is not passed for a pointer: no address is taken of the receiver. The message is the same for a generic, with its type arguments left out or written, and for a plain function.

```ents
type Pt = (q: i32, r: i32)

func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func push(comptime T: type, v: *mut Vec(T), x: T) { }
func norm(p: *Pt) -> i32 => p.q + p.r

func f(v: Vec(u32)) { v.push(7) }
func g(v: Vec(u32)) { v.push(u32, 7) }
func h(p: Pt) -> i32 => p.norm()
```

```errors
push takes *mut Vec(u32) first; the receiver is a Vec(u32), which is held in registers and has no address
push takes *mut Vec(u32) first; the receiver is a Vec(u32), which is held in registers and has no address
norm takes *Pt first; the receiver is a Pt, which is held in registers and has no address
```

Nor is it passed for an optional pointer. Where the receiver doesn't decide what the parameter is of, that is said first.

```ents
type Pt = (q: i32, r: i32)
func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (n: [*]mut u32, mask: u32)
func exact(k: u32) -> u32 => k
func count(comptime K: type, comptime hash: (K) -> u32, t: *Tally(K, hash)) -> u32 => t.mask
func ends(comptime A: type, comptime B: type, p: *(first: A, second: B)) -> u32 => 1
func norm(p: ?*Pt) -> i32 => 1

func f(t: Tally(u32, exact)) -> u32 => t.count()
func g(p: (u8, u16)) -> u32 => p.ends()
func h(p: Pt) -> i32 => p.norm()
```

```errors
cannot infer hash for 'count': no argument is a Tally(K, hash) made with a function for it; write the comptime arguments
cannot infer A for 'ends': write the type arguments, as in p.ends(u32, u32)
norm takes ?*Pt first; the receiver is a Pt, which is held in registers and has no address
```

An array written out is no such value: laid out with `&` for a pointer, it is laid out in memory, as it is when it is written as the first argument, rows known only at run time and all.

```ents
func tsum(m: *[2][3]i32) -> i32 => m[1][2]

func f(x: i32) -> i32 => (&[[x, 2, 3], [4, 5, 6]]).tsum()
func g(x: i32) -> i32 => (&[[1, 2, 3], [x; 3]]).tsum()
```

Nor is a pointer followed for a value: the receiver is an argument like any other.

```ents
type Pt = (q: i32, r: i32)
func norm(p: Pt) -> i32 => p.q + p.r

func f(p: *Pt) -> i32 => p.norm()
func g(p: *Pt) -> i32 => p.*.norm()
```

```errors
receiver: cannot assign *Pt to Pt
```

Neither a member nor a function of the name is one error. A variable of the name is no function.

```ents
type Pt = (q: i32, r: i32)
func double(n: u32) -> u32 => n * 2

func f(p: Pt, x: u32) -> u32 => p.area(x, 2)
func g(x: u32) -> u32 => x.dubble().double()
func h(x: u32, twice: u32) -> u32 => x.twice()
```

```errors
no field 'area' on type Pt, and no function 'area' accepts (Pt, u32, int(2))
no field 'dubble' on type u32, and no function 'dubble' accepts (u32)
no field 'twice' on type u32, and 'twice' here is the parameter twice: u32, which is no function
```

A field that is called is still the field. Where a function of its name is there, the error says how that one is called.

```ents
type Box = (size: u32, n: u32)
func size(b: Box) -> u32 => 99

func f(b: Box) -> u32 => b.size()
func g(b: Box) -> u32 => b.n()
```

```errors
cannot call non-function type: u32 ('size' is a field here, and a field wins over the function 'size': write size(...))
cannot call non-function type: u32
```

A receiver with an error of its own is that error alone, however long the chain.

```ents
func double(n: u32) -> u32 => n * 2

func f() -> u32 => nope.double().double().double()
```

```errors
unknown identifier 'nope'
```

The other errors of `x.f(a)` are those of `f(x, a)`, said of the call as it was written: `x` is the receiver, and the arguments are counted after it.

```ents
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func zero(comptime T: int) -> T => 0
func double(n: u32) -> u32 => n * 2
func nothing() -> u32 => 0

func a(x: u32) -> u32 => x.double(1)
func b(x: f64) -> u32 => x.double()
func c(x: u32) -> u32 => x.max()
func d(x: u32) -> u32 => x.max(u8, 3)
func e(x: u32) -> u32 => x.zero()
func f(x: u32) -> u32 => x.nothing()
func g(x: u32) -> u32 => x.max(u32, 1.5)
```

```errors
'double' expected 0 arguments after the receiver, got 1
receiver: cannot assign f64 to u32
'max' expects 1 argument after the receiver, or 2 with its type argument written; got 0
receiver: cannot assign u32 to u8
receiver of 'zero' must be a type: T is a type parameter
'nothing' expected 0 arguments, got 1: the receiver is one
argument 2: cannot assign float(1.5) to u32
```

What a message suggests writing is in the form the call has.

```ents
func make(comptime T: int, n: u32) -> T => n as T
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

func a(x: u32) -> u64 => x.make()
```

```errors
cannot infer T for 'make': write the type argument, as in x.make(u32)
```

A receiver that is a literal is laid out only where that is written, and is none only for an optional.

```ents
func sum(comptime T: int, p: *[2]T, n: T) -> T => p[0] + p[1] + n
func len(comptime T: type, s: []T) -> u32 => s.len

func a(x: u8) -> u8 => [1, x].sum(u8, 1)
func b(x: u8) -> u32 => [x].len(u8)
func c() -> u32 => none.len(u8)
```

```errors
receiver: a literal is laid out in memory only where written so: write `(&[1, x])` for a *[2]u8
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
receiver: cannot assign none to []u8: only an optional (?*T, ?[]T) has a none
```

## Calls in a generic body

A call in a generic's body is checked where the generic is declared: a value of a type parameter is of no other type, so it is given to a generic, or to a comptime function parameter, and never to a function of concrete types. Where each key type needs a function of its own, the generic takes it as a comptime function parameter (8.6), and every call is a direct one.

```ents
type Pt = (q: i32, r: i32)

func eq_pt(a: Pt, b: Pt) -> bool => a.q == b.q && a.r == b.r
func eq_u32(a: u32, b: u32) -> bool => a == b
func index_of(comptime T: type, xs: []T, x: T, comptime eq: (T, T) -> bool) -> u32 {
  for i, e in xs {
    return i when e.eq(x)
  }
  return xs.len
}

data nums = [3:u32, 5, 8]
data pts: []Pt = [(1, 2), (3, 4)]

test "each element type has its own eq" {
  assert nums.index_of(8, eq_u32) == 2
  assert index_of(pts, Pt(3, 4), eq_pt) == 1
  assert pts.index_of(Pt(9, 9), eq_pt) == 2
}
```

A number is widened with a cast, which a type parameter of a number class has.

```ents
func wide(n: u64) -> u64 => n + 1
func step(comptime T: int, x: T) -> u64 => wide(x as u64) + (x as u64).wide()

test "widened with a cast" {
  assert step(4:u8) == 10
  assert step(4:u64) == 10
}
```

### Rejected

A function of concrete types given a value of a type parameter is an error where the generic is declared, whatever the instances would be.

```ents
type Pt = (q: i32, r: i32)

func eq(a: Pt, b: Pt) -> bool => a.q == b.q && a.r == b.r
func hash(k: u32) -> u32 => k
func index_of(comptime T: type, xs: []T, x: T) -> u32 {
  for i, e in xs {
    return i when eq(e, x)
  }
  return xs.len
}
func same(comptime K: type, a: K, b: K) -> bool => hash(a) == hash(b) && a.hash() == b.hash()

export func f(xs: []u32) -> u32 => index_of(xs, 3)
export func g(a: f64, b: f64) -> bool => same(a, b)
```

```errors
no function 'eq' accepts (T, T)
no function 'hash' accepts (K)
```

A function that is not declared at all is an unknown name, as anywhere. With a receiver the error also says that the type has no such member.

```ents
func index_of(comptime T: type, xs: []T, x: T) -> u32 {
  for i, e in xs {
    return i when eq(e, x)
  }
  return xs.len
}
func bucket(comptime K: type, k: K, n: u32) -> u32 => k.hash() % n

export func f(xs: []u32) -> u32 => index_of(xs, 3)
export func g(x: f64) -> u32 => bucket(x, 4)
```

```errors
unknown identifier 'eq'
no field 'hash' on type K, and no function 'hash' accepts (K)
```

A call with the wrong number of arguments is no requirement on the type. It reads as in any function.

```ents
func eq(a: u32, b: u32) -> bool => a == b
func has(comptime T: type, xs: []T, x: T) -> bool => eq(xs.ptr[0])

export func f(xs: []u32) -> bool => has(xs, 3)
```

```errors
'eq' expected 2 arguments, got 1
argument 1: cannot assign T to u32
```

A function value is not called, in an instance as anywhere: a generic takes the function it calls as a comptime parameter.

```ents
func apply(comptime T: type, f: (T) -> T, x: T) -> T => f(x)

export func g(x: u32, inc: (u32) -> u32) -> u32 => apply(inc, x)
```

```errors
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (T) -> T), can be called
```

A generic function's name is one function's too.

```ents
func hash(comptime T: type, k: T) -> u32 => sizeof(T)
func hash(k: u32) -> u32 => k
```

```errors
'hash' is already declared
```

## Value parameters

A comptime parameter of an integer type, `comptime n: u32`, is given a number. Each number makes an instance, which is the generic with the number put where the name is read, and compiles to the function written by hand for that number (reference 8.7).

### Accepted

The number written, inferred from a length, or written as a constant expression: three calls, two instances.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 {
  let total: u32 = 0
  for i in n {
    total += xs[i]
  }
  return total
}

data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36, 49, 64]

export func a() -> u32 => sum(primes)
export func b() -> u32 => sum(8, squares)
export func c() -> u32 => sum(2 + 2, primes)
```

```ents same-wasm
func sum_4(xs: *[4]u32) -> u32 {
  let total: u32 = 0
  for i in 4 {
    total += xs[i]
  }
  return total
}
func sum_8(xs: *[8]u32) -> u32 {
  let total: u32 = 0
  for i in 8 {
    total += xs[i]
  }
  return total
}

data primes = [2:u32, 3, 5, 7]
data squares = [1:u32, 4, 9, 16, 25, 36, 49, 64]

export func a() -> u32 => sum_4(primes)
export func b() -> u32 => sum_8(squares)
export func c() -> u32 => sum_4(primes)
```

A value parameter with a type parameter and a comptime function parameter, called as a method and written out: one instance, `sort<8|i32|ascending>`.

```ents
func sort(comptime n: u32, comptime T: type, xs: *mut [n]T, comptime before: (T, T) -> bool) {
  for i in n {
    for j in n {
      if before(xs[i], xs[j]) {
        let t = xs[i]
        xs[i] = xs[j]
        xs[j] = t
      }
    }
  }
}
func ascending(a: i32, b: i32) -> bool => a < b

data nums = mut [5:i32, 3, 8, 1, 9, 2, 7, 4]

export func up() { nums.sort(ascending) }
export func up2() { sort(8, i32, nums, ascending) }

test "sorted" {
  up()
  assert nums[0] == 1
  assert nums[7] == 9
}
```

```ents same-wasm
func sort_8(xs: *mut [8]i32) {
  for i in 8 {
    for j in 8 {
      if ascending(xs[i], xs[j]) {
        let t = xs[i]
        xs[i] = xs[j]
        xs[j] = t
      }
    }
  }
}
func ascending(a: i32, b: i32) -> bool => a < b

data nums = mut [5:i32, 3, 8, 1, 9, 2, 7, 4]

export func up() { sort_8(nums) }
export func up2() { sort_8(nums) }

test "sorted" {
  up()
  assert nums[0] == 1
  assert nums[7] == 9
}
```

Value parameters of `u8`, `i32` and `u64`. The number is held as its type holds it: `~0` for a `u8` is 255. Instances are in the order of their names as text, so `shift<-3>` comes before `shift<3>`.

```ents
func shift(comptime k: i32, x: i32) -> i32 => x + k
func mask(comptime m: u8, x: u8) -> u8 => x & m
func big(comptime n: u64, x: u64) -> u64 => x + n

export func s(x: i32) -> i32 => shift(0 - 3, x) + shift(3, x)
export func m(x: u8) -> u8 => mask(0xFF, x) & mask(15, x)
export func b(x: u64) -> u64 => big(5000000000, x)

test "numbers of three types" {
  assert s(10) == 20
  assert m(255) == 15
}
```

```ents same-wasm
func shift_m3(x: i32) -> i32 => x + -3
func shift_3(x: i32) -> i32 => x + 3
func mask_15(x: u8) -> u8 => x & 15
func mask_255(x: u8) -> u8 => x & 255
func big_5000000000(x: u64) -> u64 => x + 5000000000

export func s(x: i32) -> i32 => shift_m3(x) + shift_3(x)
export func m(x: u8) -> u8 => mask_255(x) & mask_15(x)
export func b(x: u64) -> u64 => big_5000000000(x)

test "numbers of three types" {
  assert s(10) == 20
  assert m(255) == 15
}
```

A value passed on in arithmetic, to a length of another generic.

```ents
func fill(comptime n: u32, xs: *mut [n]u8, v: u8) {
  for i in n {
    xs[i] = v
  }
}
func doubled(comptime n: u32, xs: *mut [n * 2]u8) { fill(n * 2, xs, 7) }

data bytes = mut [0:u8; 8]

export func h() { doubled(4, bytes) }
```

```ents same-wasm
func fill_8(xs: *mut [8]u8, v: u8) {
  for i in 8 {
    xs[i] = v
  }
}
func doubled_4(xs: *mut [8]u8) { fill_8(xs, 7) }

data bytes = mut [0:u8; 8]

export func h() { doubled_4(bytes) }
```

A constant expression as the index of a value array: `v[n - 1]` is the third value.

```ents
func last(comptime n: u32, comptime T: type, v: [n]T) -> T => v[n - 1]

export func a(x: f64) -> f64 {
  let v: [3]f64 = [x, 2.0, x * 3.0]
  return last(v)
}
```

```ents same-wasm
func last_3(v: [3]f64) -> f64 => v[2]

export func a(x: f64) -> f64 {
  let v: [3]f64 = [x, 2.0, x * 3.0]
  return last_3(v)
}
```

A generic type with value parameters. `Ring(8, u32)` is the struct its body is; a method call finds `n` and `T` through the field `items: *mut [n]T`.

```ents
func Ring(comptime n: u32, comptime T: type) -> type => (head: u32#n, count: u32, items: *mut [n]T)

func push(comptime n: u32, comptime T: type, r: *mut Ring(n, T), x: T) {
  r.items[(r.head + r.count) % n] = x
  if r.count < n {
    r.count += 1
  } else {
    r.head = (r.head + 1) % n
  }
}

data cells = mut [0:u32; 8]
data log: *mut Ring(8, u32) = mut (0, 0, cells)

export func record(x: u32) { log.push(x) }
export func record2(x: u32) { log.push(8, u32, x) }
export func size() -> u32 => sizeof(Ring(4 + 4, u32))
export func built(p: *mut [8]u32) -> u32 => Ring(8, u32)(0, 0, p).count
```

```ents same-wasm
type Ring8 = (head: u32#8, count: u32, items: *mut [8]u32)

func push_8(r: *mut Ring8, x: u32) {
  r.items[(r.head + r.count) % 8] = x
  if r.count < 8 {
    r.count += 1
  } else {
    r.head = (r.head + 1) % 8
  }
}

data cells = mut [0:u32; 8]
data log: *mut Ring8 = mut (0, 0, cells)

export func record(x: u32) { push_8(log, x) }
export func record2(x: u32) { push_8(log, x) }
export func size() -> u32 => sizeof(Ring8)
export func built(p: *mut [8]u32) -> u32 => Ring8(0, 0, p).count
```

A generic type with value parameters only, and a value it does not use: `Tagged(4)` and `Tagged(5)` are one type, as a generic type is its body.

```ents
func Words(comptime w: u32) -> type => (bits: *mut [w]u32, count: u32#(w * 32 + 1))
func Tagged(comptime n: u32) -> type => (id: u32)

func words(comptime w: u32, b: *Words(w)) -> u32 => w
func same(t: Tagged(4)) -> Tagged(5) => t

data ws = mut [0:u32; 3]
data seen: *mut Words(3) = mut (ws, 0)

export func w() -> u32 => seen.words()
```

A constructor with value arguments of a type that is not generic stays a value: `Cell(1, 2)` is a `Cell`, which decides `T`.

```ents
type Cell = (x: i32, y: i32)
func keep(comptime T: type, x: T) -> T => x

export func f() -> i32 => keep(Cell(1, 2)).x
```

A generic declares no buffer, as no function does: only `data` declares a writable cell, and a `mut` literal in an instance is refused as it is written.

```ents
func scratch(comptime n: u32) -> *mut [n]u8 => mut [0:u8; n]

export func a() -> *mut [16]u8 => scratch(16)
```

```errors
`mut [0:u8; n]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

A `def` sizes a type, also one declared after it, and a length is any constant: `[0x10]u8` is sixteen bytes.

```ents
def size = 64

export func f(p: *mut [size]u8, i: u32#size) -> u8 => p[i]
export func g(p: *[k * 2]u8) -> u32 => p.len
export func h(p: *[0x10]u8) -> u32 => p.len
export func j(p: *[sizeof(u64) * 4]u8, i: u32#(k + 1)) -> u8 => p[i]

def k = 4
```

A typed constant is what it is in any expression, in a length too: `~0:u8` is 255. An array of arrays is nested wherever it is, so `*[65536][65537]u8` points at more than a 32-bit memory holds and is too large, while the table `*[65536]*[65537]u8` holds only its row pointers.

```ents
def m = ~0:u8

export func f(p: *[m]u8, i: u32#(~0:u8)) -> u32 => p.len + i
export func g(t: *[65536]*[65537]u8, i: u32#65536) -> u32 => t[i].len
```

```ents same-wasm
export func f(p: *[255]u8, i: u32#255) -> u32 => p.len + i
export func g(t: *[65536]*[65537]u8, i: u32#65536) -> u32 => t[i].len
```

`-n` is the negative number, as `-k` is where `def k = 3` puts 3 for `k`.

```ents
func f(comptime k: i32, x: i32) -> i32 => x * -k

export func a(x: i32) -> i32 => f(3, x)
```

```ents same-wasm
func f_3(x: i32) -> i32 => x * -3

export func a(x: i32) -> i32 => f_3(x)
```

Substitution keeps a prefix minus outside the conversion. The conversion decides which value is negated.

```ents
func neg(comptime n: i32) -> f32 => -n asbits f32
func negative_zero(comptime n: i32) -> f32 => -n to f32
func widen(comptime n: i32) -> i64 => -n as i64
func annotated(comptime n: i8) -> i8 => -n:i8
func literal(comptime n: i32) -> u32 => -1.5 within u32

test "negate after converting" {
  assert neg(1065353216) == -1.0
  assert negative_zero(0) asbits u32 == 0x80000000
  assert widen(-2147483648) == 2147483648
  assert annotated(5) == -5
  assert literal(1) == 0
}
```

`n = 0` is a number like any other: a loop over the elements needs no proof.

```ents
func total(comptime n: u32, xs: *[n]u32) -> u32 {
  let t: u32 = 0
  for x in xs {
    t += x
  }
  return t
}

data nothing: *[0]u32 = []

export func z() -> u32 => total(nothing)
```

A generic nobody calls is checked all the same, where it is declared.

```ents
func f(comptime n: u32) -> u32 {
  n = 3
  return n
}
```

```errors
cannot assign to 'n': it is a comptime value parameter
```

What some number may make right is accepted at the declaration, and each instance says whether its own does (reference 8.7). A brand of a number is the one that is given another, where the numbers are the same.

```ents known-bug=#973
func Ix(comptime n: u32) -> type => brand u32
func f(comptime n: u32, x: Ix(n)) -> Ix(4) => x
func g(x: Ix(4)) -> Ix(4) => f(4, x)
test "one brand" { assert g(3 as Ix(4)) == 3 as Ix(4) }
```

```ents known-bug=#973
func Ix(comptime n: u32) -> type => brand u32
func f(comptime n: u32, x: Ix(n)) -> Ix(4) => x
func g(x: Ix(5)) -> Ix(4) => f(5, x)
```

```errors
cannot assign Ix(5) to Ix(4), in f(n = 5)
```

A constant cast to a type parameter is another number for each type, and a constant all the same.

```ents known-bug=#973
func size(comptime T: int, p: *[300 as T]T) -> u32 => p.len
func zeros(comptime T: int) -> u32 { let v = [0:u8; 300 as T]  return v.len }
data bytes: *[44]u8 = [0; 44]
data words: *[300]u16 = [0; 300]
test "each has its own" {
  assert size(u8, bytes) == 44 && size(u16, words) == 300
  assert zeros(u8) == 44 && zeros(i64) == 300
}
```

```ents known-bug=#973
func size(comptime T: int, p: *[300 as T]T) -> u32 => p.len
func f(p: *[44]u16) -> u32 => size(u16, p)
```

```errors
argument 2: cannot assign *[44]u16 to *[300]u16
```

Cast to two type parameters it is two numbers, which a call may make one. A generic type that is given one is the same type at each use.

```ents known-bug=#973
func Two(comptime T: int, comptime U: int) -> type => (a: *[300 as T]u8, b: *[300 as U]u8)
func lengths(comptime T: int, comptime U: int, t: *Two(T, U)) -> u32 => t.a.len * 1000 + t.b.len
func more(comptime T: int, comptime U: int, p: *[((300 as T) to u32) + 256]u8) -> *[(300 as U) to u32]u8 => p
data small: *[44]u8 = [0; 44]
data large: *[300]u8 = [0; 300]
data first: *Two(u8, u16) = (small, large)
data second: *Two(i64, i64) = (large, large)
test "each is its own" {
  assert lengths(u8, u16, first) == 44300 && lengths(i64, i64, second) == 300300
  assert more(u8, u16, large).len == 300
}
```

```ents known-bug=#973
func more(comptime T: int, comptime U: int, p: *[((300 as T) to u32) + 256]u8) -> *[(300 as U) to u32]u8 => p
func f(p: *[556]u8) -> *[300]u8 => more(u16, u16, p)
```

```errors
cannot assign *[556]u8 to *[300]u8, in more(T = u16, U = u16)
```

```ents known-bug=#973
func Box(comptime T: type) -> type => (item: T)
func Wide(comptime T: int) -> type => (b: Box([300 as T]u8))
func size(comptime T: int, p: *Wide(T)) -> u32 => sizeof(Wide(T))
data box: *Wide(u8) = (b: (item: [0; 44]))
test "it is the same type" { assert size(u8, box) == 44 }
```

So is a constant cast to a float type.

```ents known-bug=#973
func tenth(comptime F: float, p: *[((1.1 to F) * (10 to F)) to u32]u8) -> u32 => p.len
func odd(comptime F: float, p: *[((16777217 to F) - 16777216.0) to u32]u8) -> u32 => p.len
test "each has its own" { assert tenth(f64, "0123456789a") == 11 && odd(f32, "") == 0 && odd(f64, "0") == 1 }
```

A bound that a cast widens keeps what its narrow type says, and some `n - 1` is as much.

```ents known-bug=#963
func first(comptime n: u32, p: *[n - 1]u8, b: u8) -> u32 {
  let t = p[..b as u32]
  return t.len
}
data bytes: *[255]u8 = [0; 255]
test "all of them" { assert first(256, bytes, 255) == 255 }
```

`n` and `n / 2` are taken apart, though no `n` is below its half. An element that a number picks may be any of them, and what a cast gives and the size of a `T` that is not a number may be any number, and so may be what is computed from them.

```ents
func half(comptime n: u32, p: *[n / 2]u8) -> u8 => p[n]
func picked(comptime n: u32, i: u32#4, j: u32#9, p: *[4]u8) -> u8 { let a = [i, j]  return p[a[n % 2]] }
func one(comptime n: u32, a: [n]u32, p: *[4]u8) -> u8 { return 0 when a[1] >= 4  return p[a[1]] }
func cast(comptime n: u32, p: *[4]u8) -> u8 => p[(n as u8) as u32 + 300]
func length(comptime n: u32, p: *[4]u8) -> *[(n as u8) as u32 + 300]u8 => p
func rounded(comptime n: u32, p: *[(n to f64) to u32]u8) -> u8 => p[p.len]
func size(comptime T: type, p: *[sizeof(T)]u8) -> u8 => p[sizeof(T)]
func more(comptime T: eq, p: *[sizeof(T)]u8) -> *[sizeof(T) + 1]u8 => p
func with(comptime T: ord, p: *[sizeof((T, u32))]u8) -> *[2]u8 => p
test "the numbers that are right" {
  assert picked(2, 3, 8, &[1, 2, 3, 4]) == 4
  assert one(2, [9, 3], &[1, 2, 3, 4]) == 4
}
```

What a cast or a `~` gives depends on the type it is computed in: `~(n as u16)` is not `(~n) as u16`. An address is 0 only where it is 0 for every number.

```ents
func apart(comptime n: u8, p: *[(~(n as u16)) - ((~n) as u16)]u8) -> u32 => p.len
func address(comptime n: i32) -> *u8 => min(n, 0) as *u8
export func f(p: *[65280]u8) -> u32 => apart(3, p)
export func last() -> *u8 => address(-1)
```

```ents
func address(comptime n: i32) -> *u8 => min(n, 0) as *u8
func none_of(comptime n: i32) -> *u8 => (n * 0) as *u8
export func first() -> *u8 => address(3)
```

```errors
cannot cast (n * 0) to *u8: a plain pointer is never 0
cannot cast min(n, 0) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell, in address(n = 3)
```

A float computed from a number is one number where it is written twice, and a constant.

```ents
func same(comptime n: u32, p: *[((n to f64) * 2.5) to u32]u8) -> *[((n to f64) * 2.5) to u32]u8 => p
func zero(comptime n: u32, p: *[((n to f64) - (n to f64)) to u32]u8) -> *[0]u8 => p
func f(p: *[7]u8, q: *[0]u8) -> u32 => same(3, p).len + zero(3, q).len
```

Such an error is each instance's own.

```ents
func half(comptime n: u32, p: *[n / 2]u8) -> u8 => p[n]
func picked(comptime n: u32, i: u32#4, j: u32#9, p: *[4]u8) -> u8 { let a = [i, j]  return p[a[n % 2]] }
func cast(comptime n: u32, p: *[4]u8) -> u8 => p[(n as u8) as u32 + 300]
func size(comptime T: type, p: *[sizeof(T)]u8) -> u8 => p[sizeof(T)]
func f(p: *[4]u8, i: u32#4, j: u32#9) -> u8 => half(8, p) + picked(1, i, j, p) + cast(4, p) + size(u32, p)
```

```errors
index 8 out of bounds for *[4]u8, in half(n = 8)
index type u32#9 may exceed *[4]u8 bounds
index 304 out of bounds for *[4]u8, in cast(n = 4)
index 4 out of bounds for *[4]u8, in size(T = u32)
```

What two paths say is known after them where some number makes it one thing: with `n` 2, `i + n < s.len` is `i + 2 < s.len`. Another number's instance says what is not proven there.

```ents
func f(comptime n: u32, s: []u8, i: u32) -> u8 {
  let c: u8 = 0
  if i + n < s.len { c += 1 } elif i + 2 < s.len { c += 2 } else { return 0 }
  return s[i + 2] + c
}
func g(comptime n: u32, s: []u8, i: u32) -> u8 {
  let c: u8 = 0
  if i + 2 < s.len { c += 1 } elif i + n < s.len { c += 2 } else { return 0 }
  return s[i + n] + c
}

test "the number that makes both paths one" {
  assert f(2, "abcd", 1) == 'e' && g(2, "abcd", 1) == 'e' && f(2, "abcd", 2) == 0
}
```

```ents
func f(comptime n: u32, s: []u8, i: u32) -> u8 {
  let c: u8 = 0
  if i + n < s.len { c += 1 } elif i + 2 < s.len { c += 2 } else { return 0 }
  return s[i + 2] + c
}
export func e(s: []u8, i: u32) -> u8 => f(3, s, i)
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in f(n = 3)
```

What is known of one element is known of the element that a number picks, for the number that picks it, also where the element is read as other numbers.

```ents
func first(comptime n: u32, s: []u8, t: []u8, i: u32) -> u32 {
  let a = [s, t]
  assert i < a[0].u32.len
  return a[n % 2].u32[i]
}
data words = [1:u32, 2, 3]
data bytes = [9:u8, 0, 0, 0]

test "the element that the proof is of" { assert first(2, words[..].u8, bytes, 2) == 3 }
```

```ents
func first(comptime n: u32, s: []u8, t: []u8, i: u32) -> u32 {
  let a = [s, t]
  assert i < a[0].u32.len
  return a[n % 2].u32[i]
}
export func e(s: []u8, t: []u8, i: u32) -> u32 => first(1, s, t, i)
```

```errors
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in first(n = 1)
```

What is known of the element that a number picks is known of that element, and of nothing else: its type's range is no range of another variable.

```ents
func one(comptime n: u32, comptime m: u32, q: *[4]u8, j: u32, a: [n]u32#4) -> u8 {
  let x = a[m]
  let y: u8 = j
  return q[j]
}
func two(comptime n: u32, comptime m: u32, q: *[4]u8, j: u32, a: [n](u32#4, u8)) -> u8 {
  let x = a[m]
  return q[x.0] + q[j]
}
```

```errors
cannot assign u32 to u8
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

An array of 4294967295 bytes holds every end that a range can have, so a range of a `*[n]u8` with ends that are in order is right for some number. Another number's instance says that it may be none.

```ents
func keep(xs: []u8) -> u32 => xs.len
func whole(xs: *[4294967295]u8, a: u32, b: u32) -> u32 {
  return 0 when a > b
  return keep(xs[a..b])
}
func some(comptime n: u32, xs: *[n]u8, a: u32, b: u32) -> u32 {
  return 0 when a > b
  return keep(xs[a..b])
}
```

```ents
func keep(xs: []u8) -> u32 => xs.len
func some(comptime n: u32, xs: *[n]u8, a: u32, b: u32) -> u32 {
  return 0 when a > b
  return keep(xs[a..b])
}
func less(xs: *[4294967294]u8, a: u32, b: u32) -> u32 {
  return 0 when a > b
  return keep(xs[a..b])
}
export func e(xs: *[8]u8, a: u32, b: u32) -> u32 => some(8, xs, a, b)
```

```errors
argument 1: cannot assign ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first
no function 'keep' accepts (?[]u8), in some(n = 8)
```

The size of a `T` that is no number may be any number that a `u32` holds, as a size is one. So what no size makes right is said where the generic is declared.

```ents
func small(comptime T: type, j: u32) -> u32#(5 - sizeof(T)) => j
func more(comptime T: eq, j: u32) -> u32 {
  let x: u32#(sizeof((T, u32)) + 1) = j
  return x
}
```

```errors
cannot assign u32 to u32#(5 - sizeof(T))
cannot assign u32 to u32#(sizeof((T, u32)) + 1)
```

A range of data from a number on is a constant in each instance, so it may stand where a literal is laid out.

```ents
data table = "abcdefgh"
func rows(comptime n: u32) -> u32 {
  let x: *[][]u8 = &[&[6], table[n..]]
  if let row = x.*[1] { return row.len }
  return 99
}
export memory 1

test "a range of data from a number on" { assert rows(2) == 6 && rows(8) == 0 }
```

A number parameter in parentheses is the number it is alone: an element of a literal behind an address is data, and no register of the function.

```ents
func filled(comptime n: u32) -> []u8 => &[(n); 70000]
func pair(comptime n: u8) -> *[2]u8 => &[((n)), (n) + 1]

test "a number in parentheses is laid out as it is alone" {
  assert filled(7).len == 70000 && (filled(7)[69999] ?? 0) == 7 && pair(3)[1] == 4
}
```

A bound that is computed is written in one pair of parentheses.

```ents
func Ring(comptime m: u32) -> type => (a: u8, len: u32#m, items: [m]u8)
func f(comptime n: u32, r: *Ring(n + 1)) -> bool => r.len
```

```errors
cannot assign u32#(n + 1) to bool
```

An element that a number picks of an array written out is one of those written: it takes the type of its place as one that a constant picks does, and is told as one is.

```ents
def one = 1
func pick(comptime n: u32) -> i32 { let v: (x: i32, y: i32) = [(x: 1, y: 2), (y: 3, x: 4)][n]  return v.x * 10 + v.y }
func small(comptime n: u32) -> u8 => [1, 2][n] + [[1, 2], [3, 4]][n][one] + [7; 4][n]
func none_of(comptime n: u32) -> ?*u8 => [none, &7][n]
func beside(comptime n: u32, p: *(u8, u8)) -> u8 { let v = [[&(1, 2), &(3, 4)][n], p]  return v[0].0 }
func same(comptime n: u32, p: *(u8, u8)) -> bool => [&(1, 2), &(3, 4)][n] == p
func x(p: *(x: i32, y: i32)) -> i32 => p.x
func called(comptime n: u32) -> i32 => [&(1, 2), &(3, 4)][n].x()
func first(comptime T: type, rows: []*[]T, x: T) -> T { if let r = rows[0] { return r.*[0] ?? x } else { return x } }
func rows(comptime n: u8, x: u8) -> u8 => first(&[&"ef", &[3, n]], x)
func branches(comptime n: u8, c: bool) -> []*[]u8 => if c { &[&"ef", &[3, n]] } else { &[&[n]] }
test "each is the one picked" {
  assert pick(0) == 12 && pick(1) == 43 && small(0) == 10 && small(1) == 13
  assert none_of(0) == none && none_of(1) != none
  assert beside(1, &(9, 9)) == 3 && !same(0, &(9, 9)) && called(1) == 3
  assert rows(1, 9) == 'e' && branches(8, false).len == 1
}
```

```ents
func wide(comptime n: u32) -> u8 => [1, 300][n]
func x(p: *(x: i32, y: i32)) -> i32 => p.x
func called(comptime n: u32) -> i32 => [&(x: 1, y: 2), &(x: 3, y: 4)][n].x()
```

```errors
cannot assign int(1|300) to u8
cannot call non-function type: i32 ('x' is a field here, and a field wins over the function 'x': write x(...))
```

What a call gives is no constant for any `n`: it needs its proof where it is written.

```ents
func same(n: u32) -> u32 => n
func f(comptime n: u32, p: *[n]u8) -> u8 => p[same(n)]
func g(comptime n: u32, p: *[n]u8) -> u8 => p[same(n)] ?? 0
```

```errors
runtime index on *[n]u8 requires 'if let' or '??'
```

The type of a number may name another that is declared after it, which decides what the first may be, whichever way each is found.

```ents
func row(comptime m: u32#n, comptime n: u32, a: *[m]u8, b: *[n]u8) -> u32 => m * 10 + n
func three(comptime m: u32#n, comptime n: u32#k, comptime k: u32, a: *[m]u8, b: *[n]u8, c: *[k]u8) -> u32 => m + n * 10 + k * 100
func sized(comptime m: u32#(sizeof(T)), comptime T: type, a: *[m]u8, b: T) -> u32 => m
test "each is found" {
  assert row("a", "ab") == 12 && row(1, 2, "a", "ab") == 12 && "a".row("ab") == 12
  assert three("a", "ab", "abc") == 321
  assert sized("ab", 1:u32) == 2
}
```

```ents
func row(comptime m: u32#n, comptime n: u32, a: *[m]u8, b: *[n]u8) -> u32 => m * 10 + n
func sized(comptime m: u32#(sizeof(T)), comptime T: type, a: *[m]u8, b: T) -> u32 => m
func f() -> u32 => row("abc", "ab") + row(3, 2, "abc", "ab") + sized("abc", 1:u16)
```

```errors
cannot infer m for 'row': the argument gives 3, which is not a u32#2
argument 1: cannot assign int(3) to u32#2
cannot infer m for 'sized': the argument gives 3, which is not a u32#2
```

The name may stand anywhere in what the type is computed from.

```ents
func picked(comptime i: u32#((n, 1).0), comptime n: u32) -> u32 => i
func named(comptime i: u32#((a: 1, b: n).b), comptime n: u32) -> u32 => i
func typed(comptime i: u32#((1:u32#n) + 1), comptime n: u32) -> u32 => i
func sized(comptime i: u32#(sizeof([n]u8)), comptime n: u32) -> u32 => i
test "each waits for n" { assert picked(1, 4) + named(3, 4) + typed(1, 2) + sized(3, 4) == 8 }
```

```ents
func picked(comptime i: u32#((n, 1).0), comptime n: u32) -> u32 => i
func f() -> u32 => picked(4, 4)
```

```errors
argument 1: cannot assign int(4) to u32#4
```

A number may be the receiver of a method call: of a function all of whose parameters are comptime ones it is the first, and else it is the first that is not.

```ents
func twice(comptime n: u32) -> u32 => n * 2
func pad(comptime n: u32, x: u32) -> u32 => n * 2 + x
func add(x: u32, comptime n: u32) -> u32 => x + n
def k = 21
test "it is the number" {
  assert (21).twice() == 42 && k.twice() == 42 && (3).twice().add(1) == 7
  assert "abc".len.twice() == 6 && sizeof(u16).twice() == 4
  assert (5).pad(3) == 11 && (5).add(3) == 8
}
```

```ents
func twice(comptime n: u32) -> u32 => n * 2
func small(comptime n: u8) -> u32 => n * 2
func f(x: u32) -> u32 => x.twice() + (300).small() + (30:u32).small() + "abc".twice() + (3).twice(4)
```

```errors
receiver of 'twice' must be a compile-time constant: n is a comptime value parameter
receiver: cannot assign int(300) to u8
receiver of 'twice' must be a compile-time constant: n is a comptime value parameter
'twice' expects 0 arguments, or 1 with its value argument written; got 2: the receiver is one
```

A string among the elements of an array of bytes is spread in it, and counts for as many as it gives, in a repeat too. So in the rows of an array.

```ents
func size(comptime n: u32, xs: *[n]u8) -> u32 => n
func rows(comptime n: u32, comptime m: u32, xs: *[n][m]u8) -> u32 => n * 10 + m
func pair(comptime n: u32, xs: (*[n]u8, u32)) -> u32 => n
func each(comptime n: u32, xs: []*[n]u8) -> u32 => n
test "they are counted as they are laid out" {
  assert size(&["ab", "cd"]) == 4 && size(&["ab"; 2]) == 4
  assert (&["ab", "cd"]).size() == 4 && (&["ab"; 3]).size() == 6
  assert rows(&[["abc", "cde"], ["f", "ghijk"]]) == 26 && rows(&[["abc"; 2]; 3]) == 36
  assert pair((&["ab", "cd"], 1)) == 4 && each(&[&["ab", "cd"], &["abc", "d"]]) == 4
}
func branches(c: bool) -> u32 => size(if c { &["ab", "cd"] } else { "abcd" })
test "in a branch" { assert branches(true) == 4 }
```

```ents
func size(comptime n: u32, xs: *[n]u8) -> u32 => n
func f(c: bool) -> u32 => size(if c { &["ab", "cd"] } else { &["abc"] })
```

```errors
branches have different types: *[1]*[3]u8 and *[2]*[2]u8: give the value its type, as in let v: T = ..., and each branch is checked against T
```

A number is a literal as one written is, so its address is taken as that of a literal is: the number is laid out in constant data.

```ents
func cell(comptime n: u32) -> *u32 => &n
func pair(comptime n: u32) -> *(u32, u8) => &(n, 1)
func small(comptime n: u32) -> *u8 => &n
func either(comptime n: u32, c: bool) -> u32 {
  let p = if c { &n } else { &1 }
  let ps = &[&n, &(n)]
  return p.* + ps[1].*
}
func at(p: *u32) -> u32 => p.*
func method(comptime n: u32) -> u32 => (&n).at()
test "each is laid out" {
  assert cell(7).* == 7 && pair(7).*.0 == 7 && small(7).* == 7
  assert either(7, true) == 14 && method(7) == 7
}
```

```ents
func g(comptime n: u32) -> *u8 => &n
func h() -> u8 => g(300).*
```

```errors
cannot assign u32 to u8: 300 does not fit, in g(n = 300)
```

A length says what a number is where it is that number and nothing else, also in what a generic type is made of. Nothing is computed back from one that is computed.

```ents
func R(comptime k: u32) -> type => (p: *[k]u8)
func Q(comptime k: u32) -> type => (r: R(k), x: u8)
func S(comptime T: type) -> type => (p: *T)
func f(comptime n: u32, a: Q(n)) -> u32 => n
func g(comptime n: u32, a: S([n]u8)) -> u32 => n
func h(comptime n: u32, a: (*[n + 0]u8, *[n]u8)) -> u32 => n
func calls(q: Q(3), s: S([4]u8), p: *[2]u8) -> u32 => f(q) + g(s) + h((p, p))
```

```ents
func R(comptime k: u32) -> type => (p: *[k]u8)
func f(comptime n: u32, a: [n + 0]u8) -> u32 => n
func h(comptime n: u32, a: R(n + 0)) -> u32 => n
func calls(a: [3]u8, r: R(3)) -> u32 => f(a) + h(r)
```

```errors
cannot infer n for 'f': [n + 0] does not decide n, only a length that is n alone does; write the value argument, as in f(8, ...)
cannot infer n for 'h': 'R(n + 0)' has no length that is n alone; write the value argument
```

So it does in an argument of a generic type that is given that generic type itself, or comes back to it.

```ents
func Box(comptime T: type) -> type => (item: T)
func Two(comptime T: type) -> type => (a: Box(T), b: *Box(Box(T)))
func There(comptime T: type) -> type => (v: T, back: ?*Back(T))
func Back(comptime T: type) -> type => (there: *There(T))
func twice(comptime n: u32, p: *Box(Box([n]u8))) -> u32 => n
func both(comptime n: u32, comptime m: u32, p: *Two(Two([n]u8)), q: *[m]u8) -> u32 => n * 10 + m
func round(comptime n: u32, p: *Back([n]u8)) -> u32 => n
data box = (item: (item: [1:u8, 2, 3, 4]))
func f(p: *Two(Two([2]u8)), q: *Back([5]u8)) -> u32 => both(p, "abc") + round(q)
test "the length is found" { assert twice(box) == 4 }
```

A generic type that applies itself to its arguments in another order is another type there, with lengths of its own: the number is found where it is written alone, however far behind.

```ents
func Link(comptime A: type, comptime B: type) -> type => (value: A, next: ?*Link(B, A))
func Tree(comptime A: type, comptime B: type, comptime C: type) -> type => (v: A, left: ?*Tree(B, C, A), right: ?*Tree(C, A, B))
func size(comptime n: u32, p: *Link(u8, [n]u8)) -> u32 => n
func deep(comptime n: u32, p: *Tree(u8, u16, [n]u8)) -> u32 => n
data last: *Link([3]u8, u8) = (value: [1, 2, 3], next: none)
data first: *Link(u8, [3]u8) = (value: 7, next: last)
export func leaves(t: *Tree(u8, u16, [9]u8)) -> u32 => deep(t)
test "the length is found behind the first link" { assert size(first) == 3 }
```

Two arguments that are one type are still two that are written: the one that names the number alone decides it, wherever the generic type puts it.

```ents
func Link(comptime A: type, comptime B: type) -> type => (value: A, next: ?*Link(B, A))
func size(comptime n: u32, p: *Link([n + 0]u8, [n]u8)) -> u32 => n
func none_alone(comptime n: u32, p: *Link([n + 0]u8, u8)) -> u32 => n
func f(p: *Link([3]u8, [3]u8), q: *Link([3]u8, u8)) -> u32 => size(p) + none_alone(q)
```

```errors
cannot infer n for 'none_alone': 'Link([n + 0]u8, u8)' has no length that is n alone; write the value argument
```

A sum is the same number each time it is written, whatever else is made with it, so a generic type that is given one is the same type at each use.

```ents
func Buf(comptime n: u32) -> type => (len: u32, items: [n]u8)
func Three(comptime a: u32, comptime b: u32, comptime c: u32) -> type => Buf(a + b + c)
func Padded(comptime n: u32) -> type => Buf(n + n / 4 + n % 4)
func used(comptime a: u32, comptime b: u32, comptime c: u32, x: *Three(a, b, c), y: *Three(a, b, c)) -> u32 => x.len + y.len
func padded(comptime n: u32, x: *Padded(n), y: Padded(n)) -> u32 => x.len + y.len
export func main(x: *Three(1, 2, 3), y: *Padded(9)) -> u32 => used(1, 2, 3, x, x) + padded(9, y, y.*)
```

Addresses of a number of bytes each, where one number says how many for one and another for the other, are addresses of one type only where the two are the same, and slices where they are not. What is made of them is checked for both.

```ents
func rows(comptime n: u32, comptime m: u32, a: *[n]u8, b: *[m]u8, c: bool) -> (t: u32) {
  t = 0
  let r = &[a, b]
  t += r.len + r[1].len
  for s in r { t += s.len }
  for s in &[a, b] { t += s.len }
  for s in r[1..] ?? r[..] { t += s.len }
  let (x, y) = ([a, b], 1:u32)
  t += x[0].len + y
  x = [b, a]
  let z = if c { [a, b] } else { [b, a] }
  t += z[0].len + [&[a, b], &[b, a]].len
  if [a, b][0] == [b, a][1] { t += 100 }
}
func two(comptime T: type, x: [2]T) -> u32 => 2
func size(comptime T: type, x: T) -> u32 => 1
func slices(x: [][]u8) -> u32 => x.len
func given(comptime n: u32, comptime m: u32, a: *[n]u8, b: *[m]u8) -> u32 => [a, b].two() + size([a, b]) + size(&[a, b]) + slices(&[a, b]) + (&[a, b]).slices()
func typed(comptime n: u32, comptime m: u32, a: *[n]u8, b: *[m]u8) -> [2][]u8 => [a, b]
func nested(comptime n: u32) -> [2]*[]*[]*[n]u8 => [&[&[&[1; n], &[1; n]]; n + 1], &[&[&[1; n]; n + 1], &[&[1; n], &[0; n], &[1; n]]]]
test "for two lengths, and for one" {
  let (a, b) = (&[1:u8, 2], &[3:u8, 4, 5])
  assert rows(2, 3, a, b, true) == 125 && rows(2, 2, a, a, true) == 121
  assert given(2, 3, a, b) == 8 && typed(2, 3, a, b)[1].len == 3
  assert nested(2)[0].*.len == 3 && nested(2)[1].*.len == 2
}
```

The length of a slice that a nested function takes is the same there, where it is counted from a number too.

```ents
func sum(comptime n: u32, w: *[n]u8) -> (t: u32) {
  t = 0
  let s = w[1..n]
  func add(z: u32#(n - 1)) { t += s[2] + s[z] }
  add(0)
  func each() { for i in n - 1 { t += s[i] } }
  each()
}
func middle(comptime n: u32#5, w: *[8]u8) -> (t: u32) {
  t = 0
  let s = w[n..8]
  func add() { t += s[2] }
  add()
}
test "sum" {
  let w = &[1:u8, 2, 3, 4, 5, 6, 7, 8]
  assert sum(8, w) == 4 + 2 + 35 && middle(3, w) == 6
}
```

What is known of `x * n` is known of it wherever it is written, for as long as `x` holds what it held.

```ents
func read(comptime n: u32, xs: *[16]u8, x: u32) -> u8 {
  let a = x * n
  if a < 16 { return xs[x * n] + xs[n * x] }
  return 0
}
test "it is one number" { assert read(3, "0123456789abcdef", 2) == 108 }
```

```ents
func assigned(comptime n: u32, xs: *[16]u8, x: u32) -> u8 {
  let a = x * n
  x += 1
  if a < 16 { return xs[x * n] }
  return 0
}
func in_a_loop(comptime n: u32, xs: *[16]u8, x: u32) -> u8 {
  let sum: u8 = 0
  if x * n < 16 {
    for _ in 4 { sum += xs[x * n]  x += 1 }
  }
  return sum
}
func in_a_pass(comptime n: u32, xs: *[16]u8, x: u32) -> u8 {
  let sum: u8 = 0
  for _ in 4 {
    let a = x * n
    x += 1
    if a < 16 { sum += xs[x * n] }
  }
  return sum
}
func by_a_function(comptime n: u32, xs: *[16]u8, x: u32) -> u8 {
  func next() { x += 1 }
  let a = x * n
  next()
  if a < 16 { return xs[x * n] }
  return 0
}
func f(xs: *[16]u8, x: u32) -> u8 => assigned(3, xs, x) + in_a_loop(3, xs, x) + in_a_pass(3, xs, x) + by_a_function(3, xs, x)
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in assigned(n = 3)
'x * n' and '16' were compared, but the loop on line 10 assigns 'x': compare them again before this index, in in_a_loop(n = 3)
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in in_a_pass(n = 3)
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in by_a_function(n = 3)
```

A comparison with a number leaves what the type of the value holds: a byte is an index of 300 elements whatever it was compared with.

```ents
func mark(comptime m: u32, q: *mut [m]u8, e: u8) {
  return when e > m
  q[e] = 1
}
func next(comptime m: u32, q: *mut [m]u8, e: u8) {
  return when e > m
  q[e + 1] = 1
}
func loops(comptime m: u32, q: *mut [m]u8, e: u8) {
  let k = e
  while k < m - 1 { q[k] = 1  k += 1 }
}
func wide(comptime m: u32, q: *mut [m]u8, e: u16) {
  let k = e
  return when k > m
  q[k] = 1
}
func within_m(comptime m: u32, e: u8) -> u32#m {
  return 0 when e > m
  return e
}
export func main(q: *mut [300]u8, r: *mut [70000]u8, e: u8) -> u32 {
  mark(300, q, e)
  next(300, q, e)
  loops(300, q, e)
  wide(70000, r, e)
  return within_m(300, e)
}
```

A generic may be named in its own signature where it does not need itself: a generic type behind a pointer in its own body, a comptime function parameter whose type names another application, and two generics whose signatures name the same types and that call each other.

```ents
func Node(comptime T: type) -> type => (value: T, next: ?*Node(T))
func Pair(comptime n: u32) -> type => (a: [n]u8, b: ?*Pair(n))
func Bag(comptime K: type, comptime hash: (*Node(K), K) -> u32) -> type => (n: u32, first: ?*Node(K))
func hash_node(s: *Node(u32), k: u32) -> u32 => k + s.value
func len(comptime T: type, p: *Node(T)) -> (n: u32) {
  n = 1
  if let next = p.next { n += len(next) }
}
func a(comptime n: u32, p: *Pair(n), q: ?*Pair(n)) -> u32 => if let r = q { b(r, p) } else { n }
func b(comptime n: u32, p: *Pair(n), q: *Pair(n)) -> u32 => a(q, p.b)
func size(comptime K: type, comptime hash: (*Node(K), K) -> u32, s: *Bag(K, hash), k: K) -> u32 {
  if let first = s.first { return hash(first, k) }
  return 0
}
export func main(p: *Node(u8), q: *Pair(3), s: *Bag(u32, hash_node)) -> u32 => len(p) + a(q, none) + size(s, 7)
```

A method call with its number written: the receiver is a name, an element of an array written out, or an array written out, which has the type that the number gives the parameter.

```ents
func f(comptime n: u32, p: *[n]u8) -> u32 => n
func w(comptime n: u32, p: [n]u8) -> u32 => n + p[0]
export func at(p: *[1]u8) -> u32 => p.f(1) + [p, p][0].f(1)
func sum() -> u32 => [7, 8].w(2) + [9].w(1)

test "the array is the parameter's" { assert sum() == 19 }
```

A parameter whose type names a number and does not depend on it has that type at once, and waits for no other argument: a receiver that is written out has its fields' names, an empty array its type, and a literal the type it meets.

```ents
func Skip(comptime n: u32) -> type => u32
func pairs(comptime n: u32, ps: [2](x: u32, y: Skip(n)), q: *[n]u8) -> u32 => ps[0].x + ps[1].y + n
func none_of(comptime n: u32, a: [n - n]u8, q: *[n]u8) -> u32 => n
func sized(comptime n: u32, a: [sizeof(Skip(n))]u8, q: *[n]u8) -> u32 => n + a[3]
func plain(comptime n: u32, a: Skip(n), q: *[n]u8) -> u32 => a / 1000000000 + n
data three = [0:u8; 3]
func all() -> u32 => [(1, y: 2), (y: 30, x: 4)].pairs(three) + pairs([(1, y: 2), (y: 30, x: 4)], three) + none_of([], three) + sized([1, 2, 3, 40], three) + plain(4000000000, three)

test "the type is the parameter's at once" { assert all() == 34 + 34 + 3 + 43 + 7 }
```

A length that is computed is the length it comes to: `[n + 0]u8` is the type that `[n]u8` is, and `Ix(n + 0)` the brand that `Ix(n)` is. Each is given where the other is taken, behind an address and in the type of a function, and the two are one type for the branches of an `if`. Only what decides `n` tells them apart.

```ents
func Ix(comptime n: u32) -> type => brand u32
func pick(comptime n: u32, comptime make: (*[n]u8) -> Ix(n + 0), a: *[n + 0]u8) -> Ix(n) => make(a)
func same(comptime n: u32, a: *[n]u8, b: *[n + 0]u8, i: Ix(n), j: Ix(n + 0), flip: bool) -> u32 {
  let c: *[n + 0]u8 = a
  let d: *[(n)]u8 = b
  let e = if flip { a } else { b }
  let x: Ix(n) = j
  let y: Ix(n + 0) = if flip { i } else { j }
  return (c[0] + d[0] + e[0]) as u32 + (x as u32) + (y as u32) + n
}
func first(p: *[3]u8) -> Ix(3) => p[0] as Ix(3)
data three = [5:u8, 6, 7]
func all() -> u32 => same(three, three, 1 as Ix(3), 2 as Ix(3), true) + same(3 + 0, three, three, 1 as Ix(3), 2 as Ix(3), false) + (pick(first, three) as u32)

test "a length that is computed is the length it comes to" { assert all() == 21 + 22 + 5 }
```

A length in a type that a generic type is given is as it is written there: `items: T` is `[n]u8`, which decides, and `more: V(n + 0)` is a `[n]u8` that does not.

```ents
func V(comptime n: u32) -> type => (items: [n]u8)
func U(comptime T: type, comptime n: u32) -> type => (items: T, more: V(n))
func d(comptime n: u32, p: *U([n * 1]u8, n)) -> u32 => n
func e(comptime n: u32, p: *U([n]u8, n + 0)) -> u32 => n
func h(comptime n: u32, comptime k: ([n]u8) -> u32) -> u32 => n
func k4(a: [4]u8) -> u32 => 4
data u = [1:u8, 2, 3, 4, 5, 6, 7, 8]

test "the length that is the name alone decides" { assert d(u as *U([4]u8, 4)) + e(u as *U([4]u8, 4)) + h(k4) == 12 }
```

The literals of a declaration are measured by the number too, also those of an array that one is picked from.

```ents
func only(comptime n: u32, c: i16) -> *[n]i16 => &[c]
func either(comptime n: u32, c: i16) -> [n]i16 => [[c], [1]][1]
test "one" { assert only(1, 7).*[0] == 7 && either(1, 7)[0] == 1 }
```

```ents known-bug=#1068
func pick(comptime n: u32, c: i16) -> *[n]i16 => [&[c], &[1]][1]
func among(comptime n: u32, c: i16) -> *[1]*[n]i16 => [&[(&[c], "ab").0], &[&[1]]][1]
test "one" { assert pick(1, 7).*[0] == 1 && among(1, 7).*[0].*[0] == 1 }
```

### Rejected at the declaration

Each of these is one mistake and one error.

An upper-case name: a value parameter is named as a value is.

```ents
func f(comptime N: u32, p: *[N]u8) -> u32 => 0
```

```errors
a value parameter's name starts with a lower-case letter: write 'comptime n: u32'
```

A type parameter as the type of a value parameter, and a slice.

```ents
func f(comptime T: type, comptime n: T) -> u32 => 0
func g(comptime s: []u8) -> u32 => 0
```

```errors
comptime parameter 'n' is T: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
comptime parameter 's' is []u8: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)
```

The name of a `def` of the module, which the parser would put in for the name.

```ents
def n = 4
func f(comptime n: u32) -> u32 => 0
```

```errors
comptime parameter 'n' has the name of a def declared in this module
```

Two parameters cannot share a name. A field in the returned tuple can have a parameter’s name.

```ents
func f(comptime n: u32, n: u32) -> u32 => 0
func g(comptime n: u32, x: u32) -> (n: u32, x: u32) => (n:, x:)
```

```errors
parameter 'n' is declared twice
```

A run-time parameter as a length.

```ents
func f(len: u32, p: *[len]u8) -> u32 => 0
```

```errors
array length must be a compile-time constant: 'len' is a parameter; to give it at compile time, write comptime len: u32
```

A length that names nothing.

```ents
func f(comptime n: u32, p: *[m]u8) -> u32 => 0
```

```errors
unknown identifier 'm'
```

A generic type with a parameter that is neither a type nor an integer.

```ents
func Box(comptime x: f64) -> type => (a: u32)
```

```errors
generic type 'Box' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)
```

What no number makes right is said here, whether or not the function is called. `x - n` is any `u32` where `x` is, whatever `n` is, and nothing is below 0.

```ents
func c(comptime n: u32, q: *[4]u8, x: u32, y: u32) -> u8 { if x + n < 4 { return q[y] } return 0 }
func d(comptime n: u32, q: *[4]u8, x: u32) -> u8 => q[x - n]
func e(comptime n: u32, q: *[0]u8, x: u32) -> u8 { if x > 5 { return q[x - n] } return 0 }
func f(comptime n: u32, s: []u8, x: u32) -> u8 { assert s.len >= x + 3 && x < 100  return s[x + n] }
```

```errors
runtime index on *[4]u8 requires 'if let' or '??'
runtime index on *[4]u8 requires 'if let' or '??'
runtime index on *[0]u8 requires 'if let' or '??'
runtime index on []u8 requires 'if let' or '??'
```

What a call gives is any number of its type, whatever it is given.

```ents
func id(x: u32) -> u32 => x
func f(comptime n: u32, p: *[4]u8) -> u8 => p[id(n)]
func g(comptime n: u32) -> u32#5 => id(n)
```

```errors
runtime index on *[4]u8 requires 'if let' or '??'
cannot assign u32 to u32#5
```

A range without a value, whatever the numbers beside it are.

```ents known-bug=#974
func f(comptime n: u32, x: u32#(2 / 3)) -> u32 => x + n
```

```errors
range bound must be at least 1: u32#0 has no values
```

A bound that no number brings into its type, and a length that is never one.

```ents known-bug=#974
func f(comptime n: u32, x: u8#(n + 257)) {}
func g(comptime n: u32, x: u8#(n - n)) {}
func h(comptime n: i32, p: *[min(n, -1)]u8) {}
func k(comptime n: u32, p: *[(n as u64) + 4294967296]u8) {}
func m(comptime n: u512, x: u32#(((n * n) >> 511) >> 1)) {}
```

```errors
range bound is too large for u8, which has 256 values: it is at least 257 for every number it can be given
range bound must be at least 1: u8#0 has no values
array length cannot be negative: it is at most -1 for every number it can be given
array length is too large: an array has at most 4294967295 elements: it is at least 4294967296 for every number it can be given
range bound must be at least 1: it is at most 0 for every number it can be given
```

More registers than a function takes, whatever each holds.

```ents known-bug=#974
func f(comptime n: u32, x: [1001]u32#n) -> u32 => x[0]
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes
```

`n + 16` is never `n`.

```ents known-bug=#974
func f(comptime n: u32) -> [n]u32 => [0; n + 16]
```

```errors
cannot assign [n + 16]int(0) to [n]u32
```

An array of `100 - n` has 100 elements at most, and `b` may be 101. (A `b` that is at most 100 is right for an `n` of 0.)

```ents known-bug=#974
func f(comptime n: u32, q: *[100 - n]u8, b: u32#102) -> []u8 => q[b..]
```

```errors
cannot assign ?[]u8 to []u8: it may be none
```

Nothing says that `x` is in `s`, however many elements are taken. An array of no elements has none, and `i + 8001` is not below 8001.

```ents known-bug=#974
func f(comptime n: u32, s: []u8, x: u32) -> []u8 => s[x..x + n]
func g(comptime n: u32, q: *[0]u8, i: u32#n) -> u8 => q[i]
func h(comptime n: u32, i: u32#n) -> u32#8001 => i + 8001
```

```errors
cannot assign ?[]u8 to []u8: it may be none
index type u32#n may exceed *[0]u8 bounds
cannot assign u32#(n + 8001) to u32#8001
```

What is known of `p[n]` says nothing of what lies behind another address.

```ents known-bug=#974
func f(comptime n: u32, p: *[n + 1]u32, r: *[4]u32, k: *[4]u32) -> u32 {
  if p[n] < 4 { return r[k[2]] }
  return 0
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??'
```

A number that the source does not write is shown by the parameters where that is short, and else by what it depends on. The size of a type parameter is such a number.

```ents
func f(comptime n: u32, comptime m: u32, comptime T: type, i: u32#n, j: u32#m) -> T {
  let a = i + j + sizeof(T)
  return a
}
func g(comptime n: u32, i: u32#n) -> bool => (i + 1000) * 1000 + 1000
func h(comptime n: u32, i: u32#n) -> bool => i + 1
func k(comptime n: u32, comptime m: u32, p: *[4]u8) -> u8 => p[n * 1000 + m * 1000 + 1000]
```

```errors
cannot assign u32#_ to T (_ depends on n or m or sizeof(T))
cannot assign u32#_ to bool (_ depends on n)
cannot assign u32#(n + 1) to bool
index _ out of bounds for *[4]u8 (_ depends on n or m)
```

The registers of parameters and results are counted as the fewest that they are for any numbers and types: a function is refused at its declaration where the fewest are too many, and else in the instance.

```ents
func many(comptime n: u32, a: [n]u32, b: [1000]u32) -> u32 => b[0]
func none_of(comptime T: type, a: [2]T, b: [1000]u32) -> u32 => b[0]
func f(b: [1000]u32) -> u32 => many(0, [], b) + none_of([0]u32, [[], []], b)
```

```ents
func many(comptime n: u32, a: [n]u32, b: [1000]u32) -> u32 => b[0]
func f(b: [1000]u32) -> u32 => many(1, [2], b)
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer, in many(n = 1)
```

```ents known-bug=#974
func many(comptime n: u32, a: [n + 1]u32, b: [1000]u32) -> u32 => b[0]
func given(comptime n: u32) -> [n + 1001]u32 => [0; n + 1001]
```

```errors
the parameters are at least 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the results are at least 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

A cast to a range that no value of the number is in, whatever the number is.

```ents
func f(comptime n: u32) -> u32#n => n as u32#n
func g(comptime n: u32) -> u32#n => (n + 1) as u32#n
func h(comptime n: u32) -> u32#3 => (n + 5) as u32#3
func i(comptime n: u32, x: [n]u8) -> u32#n => x.len as u32#n
func right(comptime n: u32#8, m: u32) -> u32 => (n as u32#8) + ((m & 3) as u32#(n + 4))
test "one that is in it" { assert right(3, 6) == 5 }
```

```errors
cannot cast n to u32#n: no value it may have is in the range
cannot cast (n + 1) to u32#n: no value it may have is in the range
cannot cast (n + 5) to u32#3: no value it may have is in the range
cannot cast x.len to u32#n: no value it may have is in the range
```

A generic given a set that is one type for one number and another for another: nothing is known of what it gives, and nothing is wrong with it.

```ents
func id(comptime T: type, x: T) -> T => x
func f(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let r: [2][]u8 = id([p, q])
  return r[1].len
}
func g(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let r: [2]*[2]u8 = id([p, q])
  return r[1].len
}
test "each way" { assert f(&[1, 2], &[3, 4, 5]) == 3 && g(&[1, 2], &[3, 4]) == 2 }
```

What is wrong with a cell is said of the declaration, once, however many instances there are, and no `data` is shown for a type of the generic.

```ents
func cell(comptime T: int, x: T) -> *mut T {
  let p: *mut T = mut 0
  p.* = x
  return p
}
func f() -> u32 => cell(1:u32).* + cell(2:u16).*
```

```errors
`mut 0` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

What no number makes right is refused, whatever the number is computed with.

```ents
func apart(comptime n: u32#10, p: *[4]u8, x: u32) -> u8 {
  if x + n < 4 { return p[x + 20] }
  return 0
}
func least(comptime n: u32, p: *[8]u8) -> u8 => p[min(n, 9) + 8] + p[max(n, 9)]
func bits(comptime n: u32#4, p: *[8]u8) -> u8 => p[(n ^ 5) + 8] + p[(n | 5) + 8]
func rest(comptime n: u32, c: []u8, x: u32) -> u8 {
  if let w = c[..n] { return w[x % n] }
  return 0
}
func wide(comptime n: u64, p: *[n]u8, x: u32) -> u8 => p[x]
func rows(comptime n: u32, p: *[1]u8) -> u8 {
  let i: u32 = 0
  let a = [if p[0] > 3 { i = 2  1:u8 } else { 0 }; n]
  return p[i]
}
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index min(n, 9) + 8 out of bounds for *[8]u8
index max(n, 9) out of bounds for *[8]u8
index (n ^ 5) + 8 out of bounds for *[8]u8
index (n | 5) + 8 out of bounds for *[8]u8
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[n]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[1]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

What a number computes from numbers below 0 is at least what each of the two can make it.

```ents
func size(comptime n: i32, p: *[4]u8) -> u8 => p[abs(n) + 4]
func times(comptime n: i32, comptime m: i32, p: *[4]u8) -> u8 => p[min(max(n, -10), 10) * min(max(m, -10), 10) + 200]
func half(comptime n: i32, p: *[4]u8) -> u8 => p[min(max(n, -10), 10) / 2 + 200]
func none_left(comptime n: u32#10, comptime m: u32#10) -> u32 => (n + m) - n - 10
```

```errors
index abs(n) + 4 out of bounds for *[4]u8
index _ out of bounds for *[4]u8 (_ depends on n or m)
index _ out of bounds for *[4]u8 (_ depends on n)
this is at most -1 for every number it can be given, which does not fit u32
```

A comparison of one value says nothing of another, whatever number is in it.

```ents known-bug=#974
func product(comptime n: u32, p: *[4]u8, x: u32, y: u32) -> u8 {
  if x * n < 4 { return p[y] }
  return 0
}
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A signature that needs itself. A call is no constant in a type, so a generic named in its own signature is refused there like any call: in a bound of its result, in the type of a parameter, as a method, with numbers that grow, and through another generic. Nothing is asked for again without end.

```ents known-bug=#1013
func a(comptime n: u32) -> u32#((1).a()) => 0
func b(comptime n: u32#(b(1))) -> u32 => 0
func c(comptime n: u32) -> u32#(c(n + 1)) => 0
func d(comptime n: u32) -> u32#(e(n)) => 0
func e(comptime n: u32) -> u32#((n).d()) => 0
func t(comptime T: type, x: T) -> u32#(t(1:u8)) => 0
func s(comptime n: u32, p: *[s(n, p)]u8) -> u32 => n
export func g() -> u32 => c(3) + d(2) + t(2:u8)
```

```errors
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
array length must be a compile-time constant
```

The count of a repeat is a length, and is held to what a length is: one that no number makes right is said at the declaration.

```ents known-bug=#1014
func below(comptime n: i32) { let xs = [0:u8; min(n, -1)] }
func above(comptime n: u32) { let xs = [0:u8; (n as u64) + 4294967296] }
func some(comptime n: i32) -> u8 {
  let xs = [7:u8; n + 1]
  return xs[0]
}
export func main() -> u8 => some(1)
```

```errors
repeat count cannot be negative: it is at most -1 for every number it can be given
repeat count is too large: an array has at most 4294967295 elements: it is at least 4294967296 for every number it can be given
```

### Rejected at the call

A value that is not known at compile time, for a value parameter.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0

func f(xs: []u32) -> u32 => sum(xs)
func g(x: u32, p: *[4]u32) -> u32 => sum(x, p)
```

```errors
cannot infer n for 'sum': a []u32 has no length in its type; write the value argument, as in sum(8, ...)
argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter
```

A `data` block and a type, where a number is wanted, and a number where a type is.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0
func get(comptime n: u32, comptime T: type, xs: *[n]T, i: u32#n) -> T => xs[i]

data d = [1:u8]

func f(p: *[4]u32) -> u32 => sum(d, p)
func g(p: *[4]u32) -> u32 => sum(u32, p)
func h(p: *[8]u8) -> u8 => get(8, 8, p, 0)
```

```errors
argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter
argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter
argument 2 of 'get' must be a type: T is a type parameter
```

A number the parameter's type does not hold: the errors of any argument.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0
func small(comptime n: u8, xs: *[n]u32) -> u32 => 0

func a(p: *[4]u32) -> u32 => small(300, p)
func b(p: *[4]u32) -> u32 => sum(0 - 1, p)
func c(p: *[4]u32) -> u32 => sum(1.5, p)
func d(p: *[4]u32) -> u32 => sum(4294967296, p)
func e(p: *[4]u32) -> u32 => sum(true, p)
```

```errors
argument 1: cannot assign int(300) to u8
argument 1: cannot assign int(-1) to u32
argument 1: cannot assign float(1.5) to u32
argument 1: cannot assign int(4294967296) to u32
argument 1: cannot assign bool to u32
```

So for a generic type's value parameter: an untyped constant by its value, and a typed unsigned one by its type, whose range is its value: `4:u32` is a `u32#5`, which a `u8` holds. A typed signed one has its type's rules.

```ents
func Small(comptime n: u8) -> type => (items: *[n]u8)

func a(s: Small(4:u32)) -> u32 => 0
func b(s: Small(sizeof(u64))) -> u32 => 0
func c(s: Small(300)) -> u32 => 0
func d(s: Small(300:u32)) -> u32 => 0
func e(s: Small(4:i32)) -> u32 => 0
```

```errors
argument 1 of 'Small': cannot assign int(300) to u8
argument 1 of 'Small': cannot assign u32 to u8: 300 does not fit
argument 1 of 'Small': cannot assign i32 to u8
```

Another count of arguments, and named arguments.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0
func push(comptime n: u32, comptime T: type, v: *mut [n]T, x: T) { }

func f(p: *[4]u32) -> u32 => sum(4, 4, p)
func g(p: *mut [4]u32) { push(p, 1, 2) }
func h(p: *[4]u32) -> u32 => sum(n: 4, xs: p)
```

```errors
'sum' expects 1 argument, or 2 with its value argument written; got 3
'push' expects 2 arguments, or 4 with its comptime arguments written; got 3
'sum' takes positional arguments
```

Nothing that decides `n`: no length, a length in arithmetic, a generic type with no length that is `n` alone, an array literal, a value array where a pointer is wanted.

```ents
func pow(comptime e: u32, x: u64) -> u64 => x
func fill(comptime n: u32, comptime T: type, x: T) -> u32 => 0
func set_bit(comptime n: u32, b: *mut [(n + 31) / 32]u32, i: u32#n) { }
func Tagged(comptime n: u32) -> type => (id: u32#n)
func tag(comptime n: u32, t: Tagged(n)) -> u32 => 0
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0

data seen = mut [0:u32; 4]

func a(x: u64) -> u64 => pow(x)
func b(x: u32) -> u32 => fill(x)
func c(k: u32) { set_bit(seen, k % 100) }
func d(t: Tagged(4)) -> u32 => tag(t)
func e() -> u32 => sum([1, 2, 3])
func f(v: [4]u32) -> u32 => sum(v)
func g() -> u32 => [1, 2].sum() + [1; 7].sum()
```

```errors
cannot infer e for 'pow': write the value argument, as in pow(8, ...)
cannot infer n for 'fill': write the comptime arguments, as in fill(8, u32, ...)
cannot infer n for 'set_bit': [(n + 31) / 32] does not decide n, only a length that is n alone does; write the value argument, as in set_bit(8, ...)
cannot infer n for 'tag': 'Tagged(n)' has no length that is n alone; write the value argument
cannot infer n for 'sum' from an array literal: write sum(3, ...)
cannot infer n for 'sum': write the value argument, as in sum(8, ...)
cannot infer n for 'sum' from an array literal: write .sum(2)
cannot infer n for 'sum' from an array literal: write .sum(7)
```

Once `n` is decided, every other argument is an ordinary argument.

```ents
func join(comptime a: u32, comptime b: u32, x: *[a]u8, y: *[b]u8, out: *mut [a + b]u8) { }
func get(comptime n: u32, comptime T: type, xs: *[n]T, i: u32#n) -> T => xs[i]
func pair(comptime n: u32, a: [n]f64, b: [n]f64) -> f64 => 0.0
func sum(comptime n: u32, xs: *[n]u32) -> u32 => 0

data big = mut [0:u8; 8]
data widths = [3:u16, 1, 4, 1, 5, 9, 2, 6]

func a() { join("hel", "lo", big) }
func b(k: u32) -> u16 => get(widths, k)
func c(k: u32) -> u16 => get(widths, k & 15)
func d(x: [3]f64, y: [4]f64) -> f64 => pair(x, y)
func e(v: [4]u32) -> u32 => sum(4, v)
```

```errors
argument 3: cannot assign *mut [8]u8 to *mut [5]u8
argument 2: cannot assign u32 to u32#8
argument 2: cannot assign u32#16 to u32#8
argument 2: cannot assign [4]f64 to [3]f64
argument 2: cannot assign [4]u32 to *[4]u32
```

A number for a generic type's value parameter.

```ents
func Ring(comptime n: u32, comptime T: type) -> type => (head: u32#n, items: *mut [n]T)
func Small(comptime n: u8) -> type => (items: *[n]u8)

func a(r: Ring(u32, u8)) -> u32 => 0
func b(r: Small(300)) -> u32 => 0
func c(x: u32, r: *Ring(x, u8)) -> u32 => 0
```

```errors
argument 1 of 'Ring' must be a compile-time constant: n is a comptime value parameter
argument 1 of 'Small': cannot assign int(300) to u8
argument 1 of 'Ring' must be a compile-time constant: n is a comptime value parameter
```

A number written in a method call is read once, whatever the receiver is: a name, an element of an array written out, an array written out that takes its type from the parameter, and a value where the function takes an address. Each is one error.

```ents
func f(comptime n: u32, p: *[n]u8) -> u32 => n
func S(comptime n: u32) -> type => (a: [n]u8)
func s(comptime n: u32, p: *S(n)) -> u32 => n
func w(comptime n: u32, p: [n]u8) -> u32 => n
export func nested(p: *[1]u8) -> u32 => p.f(p.f(1))
export func of_a_set(p: *[1]u8, y: u32) -> u32 => [p, p][0].f(y)
export func written_out(y: u32) -> u32 => [7].w(y + 1)
export func by_value(x: S(1), y: u32) -> u32 => x.s(y)
```

```errors
argument 1 of 'f' must be a compile-time constant: n is a comptime value parameter
argument 1 of 'f' must be a compile-time constant: n is a comptime value parameter
argument 1 of 'w' must be a compile-time constant: n is a comptime value parameter
argument 1 of 's' must be a compile-time constant: n is a comptime value parameter
```

The branches of an `if` that give the same number are no constant.

```ents
func f(comptime n: u32) -> u32 => n
export func c(b: bool) -> u32 => f(if b { 1 } else { 1 })
```

```errors
argument 1 of 'f' must be a compile-time constant: n is a comptime value parameter
```

An argument meets the type that its parameter has in the instance, whatever in that type the number is in: the argument of a brand, also behind an address of a literal. The number is found from another argument, before it or after it.

```ents
func Ix(comptime n: u32) -> type => brand u32
func take(comptime n: u32, p: *[n]u8, a: *[1]Ix(n)) -> u32 => n
func back(comptime n: u32, a: *[1]Ix(n), p: *[n]u8) -> u32 => n
func held(comptime n: u32, p: *[n]u8, a: []Ix(n), b: *(Ix(n), u8)) -> u32 => n
export func f(p: *[4]u8) -> u32 => take(p, &[1 as Ix(5)]) + back(&[1 as Ix(5)], p) + p.take(&[1 as Ix(5)])
export func g(p: *[4]u8) -> u32 => held(p, &[1 as Ix(5), 2 as Ix(5)], &(1 as Ix(4), 2)) + held(p, &[1 as Ix(4)], &(1 as Ix(5), 2))
export func ok(p: *[4]u8) -> u32 => take(p, &[1 as Ix(4)]) + back(&[1 as Ix(4)], p) + p.take(&[1 as Ix(4)]) + held(p, &[1 as Ix(4)], &(1 as Ix(4), 2))
```

```errors
argument 2: cannot assign Ix(5) to Ix(4)
argument 1: cannot assign Ix(5) to Ix(4)
argument 1: cannot assign Ix(5) to Ix(4)
argument 2: cannot assign Ix(5) to Ix(4)
argument 3: cannot assign Ix(5) to Ix(4)
```

A length decides a number where it is the name alone, each length by itself: in one parameter's type, the one beside a length that is computed decides, whichever comes first, also in the body of a generic type. The computed one is then held to the number.

```ents
func f(comptime n: u32, a: (*[n + 0]u8, ?*[n]u8)) -> u32 => n
func h(comptime n: u32, a: (*[min(n, n + 1)]u8, *[n]u8)) -> u32 => n
func V(comptime n: u32) -> type => (items: [n]u8)
func k(comptime n: u32, a: (*V(n + 0), *V(n))) -> u32 => n
export memory 1
export func g(p: *[3]u8, q: *[4]u8, r: ?*[4]u8, v: *V(3), w: *V(4)) -> u32 => f((q, r)) + h((q, q)) + k((w, w))
export func bad(p: *[3]u8, q: *[4]u8, r: ?*[4]u8, v: *V(3), w: *V(4)) -> u32 => f((p, r)) + h((p, q)) + k((v, w))
```

```errors
argument 1: cannot assign *[3]u8 to *[4]u8
argument 1: cannot assign *[3]u8 to *[4]u8
argument 1: cannot assign *V(3) to *V(4)
```

Where two lengths of one argument's type are the name alone, the first that is written decides, and the other is held to it, as the next argument is.

```ents
func both(comptime n: u32, xs: *[n][n]u8) -> u32 => n
func pair(comptime n: u32, xs: (*[n]u8, *[n][n]u8)) -> u32 => n
export memory 1
export func good(p: *[2][2]u8, q: *[2]u8) -> u32 => both(p) + pair((q, p))
export func bad(p: *[2][3]u8, q: *[3][2]u8, r: *[2]u8) -> u32 => both(p) + both(q) + pair((r, q))
```

```errors
argument 1: cannot assign *[2][3]u8 to *[2][2]u8
argument 1: cannot assign *[3][2]u8 to *[3][3]u8
argument 1: cannot assign *[3][2]u8 to *[2][2]u8
```

### Rejected in an instance

Each error is reported at its line in the generic, once for each instance, and labelled with it.

A bound of 0, and a bound past its type.

```ents
func get(comptime n: u32, comptime T: type, xs: *[n]T, i: u32#n) -> T => xs[i]
func narrow(comptime n: u32, x: u8#n) -> u8 => x

export func f() -> u8 => get("", 0)
export func g() -> u8 => narrow(300, 1)
```

```errors
range bound must be at least 1: u32#0 has no values, in get(n = 0, T = u8)
range bound 300 is too large for u8, which has 256 values, in narrow(n = 300)
```

A negative length, a length past a `u32`, and an array too large for memory.

```ents
func neg(comptime k: i32, p: *[k]u8) -> u32 => 0
func long(comptime n: u64, p: *[n]u8) -> u32 => 0
func wide(comptime n: u32, p: *[n]u64) -> u32 => 0

export func a(p: *[1]u8) -> u32 => neg(0 - 1, p)
export func b(p: *[1]u8) -> u32 => long(4294967296, p)
export func c(p: *[1]u64) -> u32 => wide(536870912, p)
```

```errors
array length cannot be negative: it is -1, in neg(k = -1)
array length 4294967296 is too large: an array has at most 4294967295 elements, in long(n = 4294967296)
array [536870912]u64 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in wide(n = 536870912)
```

What is wrong for one number hides nothing of another: each is read by itself, in a signature, in the type of another parameter and in a generic type.

```ents
func Ring(comptime n: u32) -> type => (v: [n - 1]u8, at: u32)
func ring(comptime n: u32, r: *Ring(n)) -> u32 => n
func at(comptime n: u32, r: *[n - 1]u8) -> u32 => n
func pick(comptime n: u32, comptime m: u32#(n - 1), x: u32) -> u32 => x + m

func a(r: *Ring(0), x: u32) -> u32 => pick(0, 0, x)
func b(r: *Ring(4294967294), s: *Ring(2), x: u32) -> u32 => ring(3, s) + pick(3, 2, x)
func c(p: *[2]u8) -> u32 => at(0, p) + at(5, p)
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in Ring(0)
type (v: [4294967293]u8, at: u32) is too large: 4294967297 bytes, more than the 4294967295 a 32-bit memory addresses, in Ring(4294967294)
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in pick(n = 0)
argument 2: cannot assign *Ring(2) to *Ring(3)
argument 2: cannot assign int(2) to u32#2
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in at(n = 0)
argument 2: cannot assign *[2]u8 to *[4]u8
```

The signature of an instance that another one calls is its own: the error has its name, and the calls that led there.

```ents
func below(comptime n: u32, x: u32) -> u32#n => x % n
func both(comptime n: u32, x: u32) -> u32 => below(n + 1, x) + below(n, x)
func last(comptime n: u32, x: u32) -> u32 => both(n, x)

export func f(x: u32) -> u32 => both(3, x) + last(0, x)
```

```errors
range bound must be at least 1: u32#0 has no values, in below(n = 0)
```

`n` is no variable: it cannot be assigned to, and its name cannot be bound again.

```ents
func f(comptime n: u32, p: ?*u32, x: u32) -> u32 {
  n = 3
  n += 1
  let y = 1
  (n, y) = (1, 2)
  for n in 4 { }
  if let n = p { return 1 }
  return x
}
func h(comptime n: u32) -> u32 {
  let n = 5
  return n
}

export func g(p: ?*u32, x: u32) -> u32 => f(8, p, x) + h(8)
```

```errors
cannot assign to 'n': it is a comptime value parameter
cannot assign to 'n': it is a comptime value parameter
cannot assign to 'n': it is a comptime value parameter
'n' is already declared: a loop variable cannot reuse the name of a comptime value parameter (first declared at 1:17)
'n' is already declared: an if let binding cannot reuse the name of a comptime value parameter (first declared at 1:17)
'n' is already declared in this scope (first declared at 10:17)
```

`n = 0` where the body needs an index proven: the error of the same function written by hand for 0.

```ents
func sum(comptime n: u32, xs: *[n]u32) -> u32 {
  let total: u32 = 0
  for i in n {
    total += xs[i]
  }
  return total
}

data nothing: *[0]u32 = []

export func z() -> u32 => sum(nothing)
```

```errors
runtime index on *[0]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in sum(n = 0)
```

Recursion on a value that changes: with no compile-time `if`, each instance asks for the next, until the limit of nested instantiations. The error shows how the chain began. One that counts down ends at `pow(e = 0)`, where `e - 1` is `0:u32 - 1`, which is no `u32`, as written by hand.

```ents
func pow(comptime e: u32, x: u64) -> u64 => if e == 0 { 1 } else { x * pow(e - 1, x) }
func count(comptime n: u32, x: u32) -> u32 => if x == 0 { n } else { count(n + 1, x - 1) }

export func cube(x: u64) -> u64 => pow(3, x)
export func g(x: u32) -> u32 => count(0, x)
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in pow(e = 0)
too many nested instantiations (64) while instantiating 'count': count(n = 0) → count(n = 1) → count(n = 2) → …, in count(n = 63)
```

The number put where it does not fit: `n` is `300:u32`, whose range is its value, and no `u8` holds it.

```ents
func f(comptime n: u32) -> u8 {
  let b: u8 = n
  return b
}

export func g() -> u8 => f(300)
```

```errors
cannot assign u32 to u8: 300 does not fit, in f(n = 300)
```

An error a number makes in the body of a generic type is the application's, reported once for each, with the use it was required from: `Ring(0, u32)` and `Ring(0, u8)` are two. What is made of it says nothing more. A body that applies its type to numbers that grow is stopped at once: where one no longer fits its type here, or at 1000 levels.

```ents
func Ring(comptime n: u32, comptime T: type) -> type => (head: u32#n, count: u32, items: *mut [n]T)
func T2(comptime n: u32) -> type => (a: *T2(n * 2), b: *T2(n * 2 + 1))

export func f(r: *Ring(0, u32)) -> u32 => r.count
export func g(r: *Ring(0, u8)) -> u32 => r.count
export func h(t: *T2(1)) -> u32 => 0
```

```errors
range bound must be at least 1: u32#0 has no values, in Ring(0, u32)
range bound must be at least 1: u32#0 has no values, in Ring(0, u8)
4294967296 does not fit u32: a constant does not wrap. To wrap, compute it in u64 and write to u32 after it, in T2(2147483648)
```

A length that divides by zero.

```ents
func chunk(comptime n: u32, p: *[64 / n]u8) -> u32 => p.len

export func a(p: *[8]u8) -> u32 => chunk(0, p)
```

```errors
array length divides by zero, in chunk(n = 0)
```

In an instance the numbers are known, so what to write for a constant that wraps is shown there as in any function.

```ents
func last(comptime n: u32, x: u32) -> u32 => if x > 3 { n - 1 } else { x }
func less(comptime n: u32) -> u32 => n - 2
func f() -> u32 => less(1) + last(0, 5)
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in less(n = 1)
-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in last(n = 0)
```

What the numbers of an instance make wrong in its signature is said, also where the body is refused at the declaration, and nothing more of what is refused there.

```ents
func sized(comptime m: u32, e: u8#(m + 2)) -> u8#(m) => e
func stated(comptime m: u32, e: u8#(m + 2)) -> u8 {
  let x: u8#(m + 1) = e
  return x
}
func at(comptime m: u32, p: *[4]u8) -> u8 => p[m + 4] + (1:u8#(m + 1))
export func main(p: *[4]u8) -> u8 => sized(300, 2) + stated(300, 2) + at(300, p)
```

```errors
cannot assign u8#(m + 2) to u8#m
cannot assign u8#(m + 2) to u8#(m + 1)
index m + 4 out of bounds for *[4]u8
range bound 302 is too large for u8, which has 256 values, in sized(m = 300)
range bound 300 is too large for u8, which has 256 values, in sized(m = 300)
range bound 302 is too large for u8, which has 256 values, in stated(m = 300)
```

### Rejected in any type

A length or a bound is a constant, an integer, and within its limits, also written by hand.

```ents
export func a(q: *[4]u8) -> u32 {
  let x: u32 = 4
  let p: *[x]u8 = q
  return 0
}
export func b(i: u32#(1.5)) -> u32 => 0
export func c(p: *[2.5]u8) -> u32 => 0
export func d(i: u32#0) -> u32 => 0
export func e(i: u8#300) -> u32 => 0
export func f(p: *[4294967296]u8) -> u32 => 0
export func g(p: *[1000000000]u64) -> u32 => 0
export func h() -> u32 => sizeof([536870912]u64)
```

```errors
range bound must be an integer: it is float(1.5)
array length must be an integer: it is float(2.5)
range bound must be at least 1: u32#0 has no values
range bound 300 is too large for u8, which has 256 values
array length 4294967296 is too large: an array has at most 4294967295 elements
array [1000000000]u64 is too large: 8000000000 bytes, more than the 4294967295 a 32-bit memory addresses
array length must be a compile-time constant
array [536870912]u64 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

A typed constant that its type does not hold, and a division by zero.

```ents
export func f(p: *[300:u8]u8) -> u32 => p.len
export func g(p: *[7 / 0]u8) -> u32 => p.len
```

```errors
cannot assign int(300) to u8
array length divides by zero
```

A repeat literal is an array too.

```ents
data d = mut [0:u64; 536870912]
```

```errors
array [536870912]u64 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

An array of the addresses of literals of two lengths is an array of slices, whether an element is a constant or a comptime parameter.

```ents known-bug=#954
func c(comptime n: i32, s: []i64) -> bool => s == [&[1], &[n, 3]][0]
test "one is picked" { assert c(2, &[1]) && !c(2, &[1, 2]) }
```

A length, a bound and the number of a generic type are read alike: each is a constant, and sees a `def` that is declared below it, from any declaration.

```ents
func Ring(comptime n: u32) -> type => (items: [n]u8)
data ring: *mut Ring(cap) = mut (items: [1; 8])
global g: u32#cap = 7
type Low = u32#(cap + 1)
type Row = [cap]u8
func f(r: *Ring(cap), i: Low) -> u32 => r.items.len + i + sizeof(Row)
def bytes = sizeof(Ring(cap))
def cap = 8
test "each is 8" { assert f(ring, 8) == 24 && g == 7 && bytes == 8 }
```

```ents
func size() -> u32 => 4
func f(p: *[size]u8, i: u32#size) {}
```

```errors
array length must be a compile-time constant
range bound must be a compile-time constant
```

```ents
func Ring(comptime n: u32) -> type => (items: [n]u8)
func a(r: *Ring(8 / 0)) {}
func b(r: *[8 % 0]u8) {}
func c(r: u32#(8 / 0)) {}
func d(x: u32) { let r: *[x / 0]u8 = none }
```

```errors
argument 1 of 'Ring' divides by zero
array length divides by zero
range bound divides by zero
array length must be a compile-time constant
```

Of a constant that is refused it is not said too that it is none.

```ents
def one = ((4:u32) - 9) as u8
global two = (4294967290 as i64) + 1
func f(p: *[(4:u32) - 9]u8, q: *[(4294967290 as i64) + 1]u8, i: u32#((4:u32) - 9)) {}
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
4294967290 doesn't fit i32: write 4294967290:i64, with no cast
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
4294967290 doesn't fit i32: write 4294967290:i64, with no cast
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

A name that is not declared is offered what is above the function that names it, in its signature too.

```ents
func Ring(comptime n: u32) -> type => (items: [n]u8)
def cap = 8
func e() {}
func f(x: u32#caq, r: *Ring(caq), cat: u32) {}
func g(x: *[h]u8) {}
def m = 3
```

```errors
unknown identifier 'caq' — did you mean 'cap'?
unknown identifier 'caq' — did you mean 'cap'?
unknown identifier 'h' — did you mean 'e'?
```

What is made of a type that is refused says nothing more.

```ents
func T0(comptime k: u32) -> type => (a: [k]u8)
func T1(comptime n: u32) -> type => T0(1 - 3)
func f(comptime n: u32, p: *T1(n)) -> u32 => 0 + sizeof(T1(n))
func g(p: *T1(4)) -> T1(4) => p.*
func h(p: *T1(4)) -> u32 => p.a.len + f(4, p)
```

```errors
argument 1 of 'T0': cannot assign int(-2) to u32, in T1(4)
argument 1 of 'T0': cannot assign int(-2) to u32, in T1(n)
```

Each side of a comparison may be another sum for some number, and so may both: after `i + n < s.len + n`, `i` is below the length where `n` is 0. An instance is checked with its own number.

```ents
func get(comptime n: u32, s: []u8, i: u32) -> u8 {
  if i + n < s.len + n { return s[i] }
  return 0
}
export func zero(s: []u8, i: u32) -> u8 => get(0, s, i)
test "with no more on either side it is the index" { assert zero("abc", 1) == 'b' && zero("abc", 3) == 0 }
```

```ents
func get(comptime n: u32, s: []u8, i: u32) -> u8 {
  if i + n < s.len + n { return s[i] }
  return 0
}
export func one(s: []u8, i: u32) -> u8 => get(1, s, i)
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in get(n = 1)
```

What no number makes so is refused where it is declared: another index, and an index that may be the length.

```ents
func other(comptime n: u32, s: []u8, i: u32, j: u32) -> u8 {
  if i + n < s.len + n { return s[j] }
  return 0
}
func at_most(comptime n: u32, s: []u8, i: u32) -> u8 {
  if i + n <= s.len + n { return s[i] }
  return 0
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A division by a number that may be 0 may trap, in a type parameter of integers as in an integer type: a function that ends there returns nothing where it is 0, and needs no `return`. An instance in which it is another number does.

```ents known-bug=#1043
func over(comptime T: int, comptime n: u32, x: T) -> T { let y = x / (n to T) }
func under(comptime n: u32, x: u32) -> u32 { let y = x / n }
export func f(x: u32) -> u32 => over(u32, 0, x) + under(0, x)
```

```ents known-bug=#1043
func over(comptime T: int, comptime n: u32, x: T) -> T { let y = x / (n to T) }
export func f(x: u32) -> u32 => over(u32, 2, x)
```

```errors
a block body returns with 'return x'; for a single expression write '=> x', in over(T = u32, n = 2)
```

### Where a number decides between two ways to go on

A generic's declaration is checked for all its numbers at once, so where one number would make the check go on in one way and another number in another, it takes the way on which more is known. That refuses no right program, as each such way accepts all that the other does. Here that is shown by pairs written by hand for two numbers: every line that the second module accepts, the first accepts too.

A loop has a pass, or none.

```ents
func total(p: *[3]u8) -> (t: u32) {
  t = 0
  for i in 3 { t += p[i] }
  for i in 3 { t += p[i] ?? 9 }
  for i in 3 { if let x = p[i] { t += x } }
}
test "three passes" { assert total(&[1, 2, 3]) == 18 }
```

```ents
func total(p: *[0]u8) -> (t: u32) {
  t = 0
  for i in 0 { t += p[i] }
  for i in 0 { t += p[i] ?? 9 }
  for i in 0 { if let x = p[i] { t += x } }
}
```

```errors
runtime index on *[0]u8 requires 'if let' or '??'
```

An index is proven, or it may be past the end. A fallback for one that is proven is accepted, and so is asking whether there is one.

```ents
func at(p: *[3]u8, i: u32#3) -> u32 {
  let x = p[i] ?? 9
  let there = &p[i] != none
  let rest = p[i..] ?? p[..]
  let y = p[i]
  return x + (there as u32) + rest.len + y
}
test "one that is proven" { assert at(&[1, 2, 3], 1) == 7 }
```

```ents
func at(p: *[3]u8, i: u32#4) -> u32 {
  let x = p[i] ?? 9
  let there = &p[i] != none
  let rest = p[i..] ?? p[..]
  let y = p[i]
  return x + (there as u32) + rest.len + y
}
```

```errors
index type u32#4 may exceed *[3]u8 bounds (max index 3 >= 3)
```

So with what a comparison says of a length, a step on a range, and the range that two branches have together.

```ents
func below(p: *[4]u8, s: []u8) -> (t: u32) {
  t = 0
  if s.len > 4 { return }
  for i in s.len { t += p[i] ?? 0 }
  for i in s.len { t += p[i] }
}
func next(p: *[4]u8, i: u32#3) -> u32 => (p[i + 1] ?? 0) + p[i + 1]
func either(c: bool, p: *[4]u8, a: u32#2, b: u32#4) -> u32 {
  let i = if c { a } else { b }
  return (p[i] ?? 0) + p[i]
}
data four = [1:u8, 2, 3, 4]
test "each is proven" {
  assert below(four, "abc") == 12
  assert next(four, 2) == 8
  assert either(false, four, 0, 3) == 8
}
```

```ents
func below(p: *[4]u8, s: []u8) -> (t: u32) {
  t = 0
  if s.len > 5 { return }
  for i in s.len { t += p[i] ?? 0 }
  for i in s.len { t += p[i] }
}
func next(p: *[4]u8, i: u32#4) -> u32 => (p[i + 1] ?? 0) + p[i + 1]
func either(c: bool, p: *[4]u8, a: u32#2, b: u32#5) -> u32 {
  let i = if c { a } else { b }
  return (p[i] ?? 0) + p[i]
}
```

```errors
index type u32#5 may exceed *[4]u8 bounds (max index 4 >= 4)
index type u32#5 may exceed *[4]u8 bounds (max index 4 >= 4)
index type u32#5 may exceed *[4]u8 bounds (max index 4 >= 4)
```

Two lengths are one, or two. Where they are one, an array is one value for each row of a range, and else it is nothing that the range takes.

```ents
func rows(m: *mut [2][2]u8, v: [2]u8) { m[..] = v }
func pick(c: bool, a: [2]u8, b: [2]u8) -> u8 {
  let r = if c { a } else { b }
  return r[1]
}
data m = mut [[0:u8, 0], [0, 0]]
test "one length" {
  rows(m, [1, 2])
  assert m[1][0] == 1
  assert pick(false, [1, 2], [3, 4]) == 4
}
```

```ents
func rows(m: *mut [2][3]u8, v: [2]u8) { m[..] = v }
func pick(c: bool, a: [2]u8, b: [3]u8) -> u8 {
  let r = if c { a } else { b }
  return r[1]
}
```

```errors
cannot assign [2]u8 to [2][3]u8
branches have different types: [2]u8 and [3]u8
```

A range fits a narrower type, or its values may lose bits there.

```ents
func small(x: u32#256) -> u8 {
  let z = x as u8
  let y: u8 = x
  return if x < 256 { x } else { y + z }
}
test "a range of a byte" { assert small(255) == 255 }
```

```ents
func small(x: u32#257) -> u8 {
  let z = x as u8
  let y: u8 = x
  return if x < 256 { x } else { y + z }
}
```

```errors
cannot assign u32#257 to u8
```

A range has every value of its type, and is one, or it has not. (Two generics in the place of two hand-written functions, as only a generic is given a class.)

```ents
func bytes(comptime n: u32, p: *[8]u8) -> u32 => view(u8#n, p).len
func add(comptime T: int, a: T, b: T) -> T => a + b
func twice(comptime n: u32, x: u8#n) -> u8#n => add(u8#n, x, x)

test "all of a byte" {
  assert bytes(256, &[1, 2, 3, 4, 5, 6, 7, 8]) == 8
  assert twice(256, 4) == 8
}
```

```ents
func bytes(comptime n: u32, p: *[8]u8) -> u32 => view(u8#n, p).len
func add(comptime T: int, a: T, b: T) -> T => a + b
func twice(comptime n: u32, x: u8#n) -> u8#n => add(u8#n, x, x)

test "less than all of a byte" {
  bytes(255, &[1, 2, 3, 4, 5, 6, 7, 8])
  twice(255, 4)
}
```

```errors
cannot view memory as u8#255: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern, in bytes(n = 255)
'add' needs T: int, and u8#255 is not int, in twice(n = 255)
```

A step traps, so that nothing is reached past it and nothing has to be returned there, or it does not.

```ents
func over(comptime n: u32, x: u32) -> u32 {
  let y = x / (n - 8)
}
func cut(comptime n: u32) -> u32 {
  let y = ((n to f64) * 1000000000.0) to u32
}
func shared(comptime n: u32, x: u32) -> u32 {
  let y = x / (n - 8)
  return y
}

test "past what may trap" {
  assert shared(10, 6) == 3
}
```

```ents
func over(comptime n: u32, x: u32) -> u32 {
  let y = x / (n - 8)
}
func f() -> u32 => over(8, 1) + over(9, 1)
```

```errors
a block body returns with 'return x'; for a single expression write '=> x', in over(n = 9)
```

A variable that is given a range has that one, or its own where that is less.

```ents
func more(comptime n: u32, x: u32#n) -> u32 {
  let i: u32#9000 = x
  i += 8000
  return i
}
test "few" { assert more(100, 5) == 8005 }
```

```ents
func more(comptime n: u32, x: u32#n) -> u32 {
  let i: u32#9000 = x
  i += 8000
  return i
}
func f() -> u32 => more(1001, 5)
```

```errors
cannot assign u32#9001 to u32#9000 (the result of '+='), in more(n = 1001)
```

A number makes two names one, `p[n]` and `p[2]`, `x + n` and `x + 2`, and what a comparison said of one is known of the other. Otherwise it is not.

```ents
func a(comptime n: u32, p: *[9]u32, q: *[4]u8) -> u8 { if p[2] < 4 { return q[p[n]] } return 0 }
func b(comptime n: u32, p: *[9]u32, q: *[4]u8) -> u8 { if p[n] < 4 { return q[p[2]] } return 0 }
func c(comptime n: u32, q: *[4]u8, x: u32) -> u8 { if x + n < 4 { return q[x + 2] } return 0 }
func d(comptime n: u32, q: *[4]u8, x: u32) -> u8 { if x * n < 4 { return q[x * 3] } return 0 }
func e(comptime n: u32, q: *[4]u8, x: u32) -> u8 {
  let v = [x, 1, 2]
  if v[n] < 4 { return q[v[0]] }
  return 0
}
func f(comptime n: u32, p: [*]u32, s: []u8, x: u32) -> u8 { if p[x + 1] < s.len { return s[p[x + n]] } return 0 }

test "one place" {
  let p = &[0:u32, 0, 3, 0, 0, 0, 0, 0, 0]
  let q = &[5:u8, 6, 7, 8]
  assert a(2, p, q) == 8 && b(2, p, q) == 8
  assert c(2, q, 1) == 8 && d(3, q, 1) == 8 && e(0, q, 3) == 8
  assert f(1, p as [*]u32, q, 1) == 8
}
```

```ents
func a(comptime n: u32, p: *[9]u32, q: *[4]u8) -> u8 { if p[2] < 4 { return q[p[n]] } return 0 }
func c(comptime n: u32, q: *[4]u8, x: u32) -> u8 { if x + n < 4 { return q[x + 2] } return 0 }

test "two places" {
  a(3, &[0:u32, 0, 3, 0, 0, 0, 0, 0, 0], &[5:u8, 6, 7, 8])
  c(3, &[5:u8, 6, 7, 8], 1)
}
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in a(n = 3)
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in c(n = 3)
```

Rows are addresses where they have one length, and slices where they do not. Neither is accepted where the other is, so what is made of them is taken for either, wherever it is.

```ents
func same(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let x = [p, q]
  let y: [2]*[2]u8 = x
  return y[1].len
}
func apart(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let x = [p, q]
  let y: [2][]u8 = x
  return y[1].len
}
func inside(comptime n: u32, p: *[2]u8, q: *[n]u8, c: bool) -> u32 {
  let x = [([p, q], 1:u8), ([p, p], 2)]
  let y: [2]([2][]u8, u8) = x
  let z = if c { [p, q] } else { [p, p] }
  let w: [2][]u8 = z
  return y[0].0[1].len + w[1].len
}

test "one length, or two" {
  assert same(&[1, 2], &[3, 4]) == 2
  assert apart(&[1, 2], &[3, 4, 5]) == 3
  assert inside(&[1, 2], &[3, 4, 5], true) == 6
}
```

```ents
func same(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let x = [p, q]
  let y: [2]*[2]u8 = x
  return y[1].len
}
func apart(comptime n: u32, p: *[2]u8, q: *[n]u8) -> u32 {
  let x = [p, q]
  let y: [2][]u8 = x
  return y[1].len
}

test "the other length" {
  same(&[1, 2], &[3, 4, 5])
  apart(&[1, 2], &[3, 4])
}
```

```errors
cannot assign [2][]u8 to [2]*[2]u8, in same(n = 3)
cannot convert [2]*[2]u8 to [2][]u8 implicitly: convert its fields, in apart(n = 2)
```

What a range or an address gives that some number proves and another does not is there for the first and may be missing for the other. It is taken for either, wherever it is, until its place says which.

```ents
func rest(comptime n: u32, s: []u8) -> u32 {
  assert s.len >= 4
  let p = s[n..]
  let there: []u8 = p
  p = s[1..]
  return p.len + there.len
}
func maybe(comptime n: u32, s: []u8) -> u32 {
  assert s.len >= 4
  let p = s[n..]
  let q = (&s[n], [p, none])
  p = none
  if let r = q.1[0] { return r.len }
  return if q.0 == none { 100 } else { 200 }
}
func at(comptime n: u32, r: *[8]u8, i: u32#4) -> ?*u8 {
  let p = &r[i + n]
  if p == none { return none }
  return p
}
test "one that is proven, and one that is not" {
  let s: []u8 = &[1, 2, 3, 4]
  assert rest(2, s) == 5
  assert maybe(5, s) == 100 && maybe(5, &[1, 2, 3, 4, 5, 6]) == 1
  assert at(5, &[0; 8], 3) == none && at(5, &[0; 8], 2) != none
}
```

```ents
func rest(comptime n: u32, s: []u8) -> u32 {
  assert s.len >= 4
  let p = s[n..]
  let there: []u8 = p
  p = s[1..]
  return p.len + there.len
}
func maybe(comptime n: u32, s: []u8) -> u32 {
  assert s.len >= 4
  let p = s[n..]
  p = none
  return 1
}
func f(s: []u8) -> u32 => rest(5, s) + maybe(2, s)
```

```errors
cannot assign ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first, in rest(n = 5)
cannot use .len on ?[]u8: it may be none — resolve it with 'if let' or '??' first, in rest(n = 5)
cannot assign none to []u8: only an optional (?*T, ?[]T) has a none, in maybe(n = 2). 'p' is a []u8, the type of what its let gives it, which is always there: for one that may be none, write let p: ?[]u8 = ...
```

```ents
func id(comptime T: type, x: T) -> T => x
func f(comptime n: u32, s: []u8) {
  assert s.len >= 4
  let p = id(&s[n])
  p = none
  let q = [&s[n], &s[0]]
  q[0] = none
  let wrong: u32 = p
}
```

```errors
cannot assign *u8 to u32
```

What is known of a value, of a length and of a variable is known in an instance as in the function by hand, and the declaration refuses nothing that some number proves.

```ents
func length(comptime n: u32, s: []u8) -> u8 {
  return 0 when s.len + n < 4
  return s[3]
}
func from_end(comptime n: u32, s: []u8) -> u8 {
  return 0 when s.len < 3
  return s[s.len - n]
}
func at_start(comptime n: u32, p: *[4]u8, x: u32) -> u8 {
  if x + n < 4 {
    func g() -> u8 => p[x]
    return g()
  }
  return 0
}
func two(comptime n: u32, p: *[4]u8, x: u32, y: u32) -> u8 {
  if x + y + n < 4 {
    func g() -> u8 => p[x + y]
    return g()
  }
  return 0
}
func picked(comptime n: u32#2, p: *[4]u8, x: u32) -> u8 {
  let v: [2]u32 = [x & 3, x & 3]
  v[n] = x
  return p[v[1]]
}
func back(comptime n: u32, p: *[20]u8, x: u32) -> u8 {
  let i = x - n
  if i + n < 20 { return p[i] }
  return 0
}
func cut(comptime n: u32#5, s: []u8, x: u32, y: u32#100) -> u8 {
  return 0 when s.len < 200
  let w = s[..y + n + 1]
  return 0 when x > y
  return w[x]
}
func Link(comptime n: u32) -> type => (v: u32, next: ?*Link(n % 8))
func linked(comptime n: u32, p: *Link(n)) -> u32 => p.v

export func main(s: []u8, p: *[4]u8, q: *[20]u8, r: *Link(9), x: u32, y: u32#100) -> u32 {
  let t = length(0, s) + from_end(1, s) + at_start(0, p, x) + two(0, p, x, y)
  return t + picked(0, p, x) + back(0, q, x) + cut(3, s, x, y) + linked(9, r)
}
```

```ents
func length(comptime n: u32, s: []u8) -> u8 {
  return 0 when s.len + n < 4
  return s[3]
}
func from_end(comptime n: u32, s: []u8) -> u8 {
  return 0 when s.len < 3
  return s[s.len - n]
}
func back(comptime n: u32, p: *[20]u8, x: u32) -> u8 {
  let i = x - n
  if i + n < 20 { return p[i] }
  return 0
}
export func main(s: []u8, q: *[20]u8, x: u32) -> u32 => length(1, s) + from_end(4, s) + back(1, q, x)
```

```errors
index 3 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... }), in length(n = 1)
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in from_end(n = 4)
runtime index on *[20]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }), in back(n = 1)
```

## Imported generics

A block here is checked on its own, as the editor checks a file it cannot read the imports of: a generic function imported from a source module is then known by the signature the import writes. Its calls are checked against that signature with the types filled in. What its body requires of them is found out when the program is checked, which the fixtures under `packages/compiler/tests/fixtures/generics` and `loader.test.ts` do. A block with a source import is never compiled.

### Accepted

Explicit and inferred calls, and a method call, of imported generics.

```ents
import "./containers" (
  "max" func max(comptime T: type, a: T, b: T) -> T
  "first" func first(comptime T: type, xs: []T) -> T
)

export func widest(a: u32, b: u32) -> u32 => max(u32, a, b)
export func longest(a: f64) -> f64 => a.max(0.5)
export func head(xs: []u64) -> u64 => first(xs)
```

A generic type imported as the function it is. What it is, and so what anything made of it is, is known only when the program is checked: a module that imports one and is checked on its own lists no errors, and has one warning, `imported generic types are resolved only when the program is checked`. The mistake below (`y` is declared nowhere) is reported when the program is checked.

```ents
import "./containers" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
)

export func count(x: u32) -> u32 {
  let v = vec(u32, 4)
  v.push(x)
  v.push(y)
  return v.len
}
```

### Rejected

A call of an imported generic is checked as a call of a generic declared in the module is.

```ents
import "./containers" "max" func max(comptime T: type, a: T, b: T) -> T

func f(a: i32, b: u64) -> u64 => max(a, b)
```

```errors
cannot infer T for 'max': its arguments are i32 and u64
```

```ents
import "./containers" "zero" func zero(comptime T: type) -> T

func f() -> u32 => zero()
```

```errors
cannot infer T for 'zero': write the type argument, as in zero(u32)
```

The import's signature is held to the rules of a generic's declaration.

```ents
import "./containers" "pick" func pick(T: type, a: u32, b: u32) -> u32
```

```errors
a parameter of type 'type' must be comptime: write 'comptime T: type'
```

```ents
import "./containers" "clamp" func clamp(comptime T: ord + float, x: T) -> T
```

```errors
a type parameter names one class: write `comptime T: float` (float includes ord)
```
An imported generic's name is unique in its module.

```ents
import "./containers" "max" func max(comptime T: type, a: T, b: T) -> T

func max(a: u32, b: u32) -> u32 => a
```

```errors
'max' is already declared: a generic function's name is unique in its module
```

A generic type imported from the host.

```ents
import "env" "Vec" func Vec(comptime T: type) -> type
```

```errors
a host import cannot have comptime parameters
```

## An extern struct for a type parameter

An extern struct and a packed one of the same fields are two types, so a generic has an instance for each.

```ents
type E = extern (a: u8, b: u32, c: u16)
type P = (a: u8, b: u32, c: u16)
type Out = extern (t: u8, e: E, rows: [2]E)
func Vec(comptime T: type) -> type => (ptr: [*]T, len: u32)
func at(comptime T: type, p: [*]T, i: u32) -> T => p[i]
func swap(comptime T: type, a: *mut T, b: *mut T) { let x = a.*  a.* = b.*  b.* = x }
func size(comptime T: type) -> u32 => sizeof(T)
func get(comptime T: type, v: Vec(T), i: u32) -> T => v.ptr[i]
func hold(comptime T: type, x: T) -> *[2]T => &[x, x]
data cells = mut [E(1, 2, 3), E(4, 5, 6)]
data packed = mut [P(1, 2, 3), P(4, 5, 6)]
data out = mut [Out(1, E(1, 2, 3), [E(4, 5, 6), E(7, 8, 9)])]
test "extern structs as T" {
  assert size(E) == 12 && size(P) == 7 && size(Out) == 40
  assert at(cells, 1).c == 6 && at(packed, 1).c == 6
  swap(&cells[0], &cells[1])
  assert cells[0].b == 5 && cells[1].b == 2
  swap(&packed[0], &packed[1])
  assert packed[0].b == 5 && packed[1].b == 2
  assert get((cells, 2), 1).a == 1 && get((out, 1), 0).rows[1].b == 8
  let h = hold(cells[0])
  assert h[1].b == 5
}
```

## What an address of a slice loads

Through a pointer to a slice of a type parameter only what is read is loaded, as in the function written by hand.

```ents
func len(comptime T: type, p: *[]T) -> u32 => p.*.len
func half(comptime T: type, p: *[]T, i: u32) -> u32 => (p.*[i..] ?? (p.*)[0..0]).len
func fst(comptime T: type, p: *(a: []T, b: u32)) -> u32 => p.a.len + p.b
func each(comptime T: type, p: *[]T) -> u32 { let n = 0:u32  for x in p.* { n += 1 }  return n }
func v(comptime T: type, p: *[]T) -> bool => p.*.len > 0
test "lengths" {
  let a = &[1:u8, 2, 3]
  let s: []u8 = a
  let d = &[s, s[1..] ?? s]
  let c = &d[0]
  assert len(c) == 3 && half(c, 1) == 2 && each(c) == 3 && v(c)
  assert fst(&(a: s, b: 1:u32)) == 4
}
```

## A literal for a pointer to a slice

`&[1, 2]` for a `*[]T` is a cell that holds the slice, whichever argument says what `T` is, and so is the address of a string for one of bytes.

```ents
func second(comptime T: type, a: *[]T, x: T) -> T => a.*[0] ?? x
func third(comptime T: type, x: T, a: *(T, *[]T)) -> T => a.1.*[1] ?? a.0
func first(comptime T: type, rows: []*[]T, x: T) -> T { if let r = rows[0] { return r.*[0] ?? x } else { return x } }
func g(x: i64) -> i64 => second(&[1, 2], x)
func h(x: u8) -> (u8, u8, u8) => (second(&"ab", x), third(x, &(1, &"cd")), first(&[&"ef", &[3, 1]], x))
test "read" {
  let (a, d, e) = h(9)
  assert a == 'a' && d == 'd' && e == 'e'
  assert g(9) == 1 && second(i64, &[3, 4], 9) == 3
  assert third(9:u16, &(7, &[5])) == 7
}
```

```ents
func first(comptime T: type, rows: []*[]T, x: T) -> T { if let r = rows[0] { return r.*[0] ?? x } else { return x } }
func h(x: u8) -> u8 => first(&[&"ef", &[x, 1]], x)
```

```errors
an element of *[]u8 is laid out at compile time: its values must be constants
```

```ents
func second(comptime T: type, a: *[]T, x: T) -> T => a.*[0] ?? x
func first(comptime T: type, rows: []*[]T, x: T) -> T { if let r = rows[0] { return r.*[0] ?? x } else { return x } }
export func g(x: i64) -> i64 => second(&[1, 2], x)
export func h(x: u8) -> u8 => second(&"ab", x) + first(&[&"ef", &[3, 1]], x)
```

```ents same-wasm
func second(a: *[]i64, x: i64) -> i64 => a.*[0] ?? x
func second_byte(a: *[]u8, x: u8) -> u8 => a.*[0] ?? x
func first(rows: []*[]u8, x: u8) -> u8 { if let r = rows[0] { return r.*[0] ?? x } else { return x } }
export func g(x: i64) -> i64 => second(&[1, 2], x)
export func h(x: u8) -> u8 => second_byte(&"ab", x) + first(&[&"ef", &[3, 1]], x)
```

A string after `&` is a literal as any other there: it decides what `T` is together with the arguments beside it, and not before them, as an address that exists does. So does the address of one of several.

```ents
func at(comptime T: type, p: *T, x: T) -> T => x
func one(comptime T: type, p: []T, x: T) -> T => p[0] ?? x
func a(x: [2]u8) -> [2]u8 => at(&"ab", x)
func b(x: u8#5, c: bool) -> u8 => one(&"ab", x) + one(if c { &"cd" } else { &"ef" }, x)
test "read" { assert a([1, 2])[1] == 2 && b(3, true) == 196 }
```

```ents
func at(comptime T: type, p: *T, x: T) {}
func one(comptime T: type, p: []T, x: T) {}
func a(x: u32) { at(&"ab", x) }
func b(x: u32) { at("ab", x) }
func d(x: u32) { one(&"ab", x) }
func e() { at(&"ab", [1, 2, 3]) }
```

```errors
cannot infer T for 'at': its arguments are [2]u8 and u32 (cast one side explicitly)
argument 2: cannot assign u32 to [2]u8
argument 1: cannot assign a string literal to []u32
cannot infer T for 'at': its arguments are [2]u8 and [3]int(1|2|3) (cast one side explicitly)
```

<!-- spec:end -->
