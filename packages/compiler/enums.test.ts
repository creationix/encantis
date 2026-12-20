// Enums (reference 2.9): their declarations, values, the checks on them, and
// how an if let and an elif let take one apart. The wasm an enum
// compiles to is pinned in the codegen part below.
/** biome-ignore-all lint/style/noNonNullAssertion: this is a test, it's fine */
import { describe, expect, test } from 'bun:test'
import { typecheck, type TypeCheckResult } from './checker'
import { MAX_NESTING, moduleToWat, nestingOf, type NestingLimitError } from './codegen'
import { buildMeta } from './meta'
import { documentSymbols, findReferences, gotoDefinition, hover, hoverText, rename } from './queries'
import { parse } from './parser'
import { canonicalKey, byteSize, enumLayout, enumSlots, type EnumRT, type ResolvedType, typeEquals, typeParts, typeRegisters, typeToString, unwrap, wasmTypes } from './types'

function check(source: string): TypeCheckResult {
  const result = parse(source)
  if (result.errors.length > 0) throw new Error(`Parse error: ${result.errors[0].message}`)
  return typecheck(result.module!, { source })
}

// Each error as line:col and its message, in the order reported
function errors(source: string): string[] {
  const lines = (offset: number) => {
    const before = source.slice(0, offset).split('\n')
    return `${before.length}:${before[before.length - 1].length + 1}`
  }
  return check(source).errors.map((e) => `${lines(e.offset)} ${e.message}`)
}

const COLOR = `enum Color {
  Red,
  Blue,
  Green,
  Rgb(r: u8, g: u8, b: u8),
  Hsl(h: u8, s: u8, l: u8),
  Grey(b: u8),
  Darker(c: *Color)
}
`

const JSON_ENUM = `enum Json {
  Null,
  Boolean(bool),
  Number(f64),
  String([]u8),
  Array([]Json),
  Object([]([]u8, Json))
}
`

// The enum a module declares under `name`
function enumOf(source: string, name: string): EnumRT {
  const sym = check(source).symbols.get(name)
  if (sym?.kind !== 'type') throw new Error(`no type ${name}`)
  const e = unwrap(sym.type)
  if (e.kind !== 'enum') throw new Error(`${name} is no enum`)
  return e
}

const SHAPES = `${COLOR}${JSON_ENUM}enum Dir { North, East, South, West }
type Point = (x: f32, y: f32)
enum Shape { Dot(Point), Circle(at: Point, r: f32), Path([]Point) }
enum Num { Int(i64), Float(f64), Small(f32), Pair(u8, f32) }
enum Big { Small2(u32), Large(u128) }
enum Paint { None, Solid(Color), Mix(Color, Color) }
`

describe('an enum in registers and in memory', () => {
  test('the slots of 3.1, each the one type of its values, else i64 if one is 64 bits, else i32', () => {
    const slots = (name: string) => enumSlots(enumOf(SHAPES, name)).join(' ')
    expect(slots('Dir')).toBe('')
    expect(slots('Color')).toBe('i32 i32 i32')
    expect(slots('Json')).toBe('i64 i32')
    expect(slots('Shape')).toBe('i32 i32 f32')
    expect(slots('Num')).toBe('i64 f32')
    expect(slots('Big')).toBe('i64 i64')
    expect(slots('Paint')).toBe('i32 i32 i32 i32 i32 i32 i32 i32')
    expect(wasmTypes(enumOf(SHAPES, 'Json')).join(' ')).toBe('i32 i64 i32')
    expect(typeRegisters(enumOf(SHAPES, 'Paint'))).toBe(9)
  })

  test('the layout of 4.1: the tag, the largest payload, no alignment', () => {
    const size = (name: string) => byteSize(enumOf(SHAPES, name))
    expect([size('Dir'), size('Color'), size('Json'), size('Shape'), size('Num'), size('Big'), size('Paint')]).toEqual([1, 5, 9, 13, 9, 17, 11])
    const many = (n: number) => `enum Many { ${Array.from({ length: n }, (_, i) => `V${i}`).join(' ')} }`
    expect(enumLayout(enumOf(many(256), 'Many'))?.tagBytes).toBe(1)
    expect(enumLayout(enumOf(many(257), 'Many'))?.tagBytes).toBe(2)
    expect(byteSize(enumOf(many(257), 'Many'))).toBe(2)
  })

  test('identity is structural, the name aside; the key spells the structure', () => {
    const a = enumOf('enum A { X, Y(v: u8) }', 'A')
    const b = enumOf('enum B { X, Y(v: u8) }', 'B')
    const c = enumOf('enum C { Y(v: u8), X }', 'C')
    const d = enumOf('enum D { X, Y(v: u16) }', 'D')
    expect([typeEquals(a, b), typeEquals(a, c), typeEquals(a, d)]).toEqual([true, false, false])
    expect(canonicalKey(a)).toBe('enum(X,Y(v:u8))')
    expect(canonicalKey(a)).toBe(canonicalKey(b))
    expect(typeToString(a)).toBe('A')
  })

  test('the parts of 2.12: the enum 1, each variant 1, each field what it counts', () => {
    expect(typeParts(enumOf(SHAPES, 'Dir'))).toBe(5)
    expect(typeParts(enumOf(SHAPES, 'Color'))).toBe(17)
  })

  test('a type that refers to itself through a pointer compares as the others', () => {
    const tree = (name: string) => enumOf(`enum ${name} { Leaf(value: i32), Node(left: *${name}, right: *${name}) }`, name) as ResolvedType
    expect(typeEquals(tree('T1'), tree('T2'))).toBe(true)
    expect(canonicalKey(tree('T1'))).toBe(canonicalKey(tree('T2')))
  })
})

describe('enum declarations', () => {
  test('the running examples are accepted', () => {
    const source = `${COLOR}${JSON_ENUM}enum Dir { North East South West }
type Point = (x: f32, y: f32)
enum Shape { Dot(Point), Circle(at: Point, r: f32), Path([]Point) }
enum Tree { Leaf(value: i32), Node(left: *Tree, right: *Tree) }
type Hue = Color
func f(c: Hue, j: Json, d: Dir, s: Shape, t: Tree) -> Color => c
`
    expect(errors(source)).toEqual([])
  })

  test('each capitalised name is declared once, the first standing (E1)', () => {
    const source = `enum Light { Red, Amber, Green }
enum Color { Red, Blue }
type Amber = u32
type P = (x: i32, y: i32)
type P = (a: u8)
func Vec(comptime T: type) -> type => (p: *T)
type Vec = u32
enum Json { Json }
func f(p: P) -> i32 => p.x
`
    expect(errors(source)).toEqual([
      "2:14 'Red' is already declared (first declared at 1:14)",
      "3:6 'Amber' is already declared (first declared at 1:19)",
      "5:6 'P' is already declared (first declared at 4:6)",
      "7:6 'Vec' is already declared (first declared at 6:6)",
      "8:13 'Json' is already declared (first declared at 8:6)",
    ])
  })

  test('E1 is said before anything else the module has wrong', () => {
    expect(errors('func f(x: Nope) -> u32 => 0\nenum A { X }\nenum B { X }\n')).toEqual([
      "3:10 'X' is already declared (first declared at 2:10)",
      "1:11 unknown type 'Nope'",
    ])
  })

  test('an enum whose variant is refused keeps it, as its structure', () => {
    // The pattern finds Red in B, though the name Red is A's.
    const source = `enum A { Red }
enum B { Red, Blue }
func f(b: B) -> u32 => if let Red = b { 1 } elif let Blue = b { 2 }
func g() -> A => Red
`
    expect(errors(source)).toEqual(["2:10 'Red' is already declared (first declared at 1:10)"])
  })

  test('what is wrong in a declaration (E2 to E7)', () => {
    const source = `enum Never {}
enum Bad { A(x: Nope) }
enum Twice { Rgb(r: u8, r: u8) }
enum List { Nil, Cons(i32, List) }
type Pair = (l: List2, n: u32)
enum List2 { Nil2, More(Pair) }
enum Call { Fn((u32) -> u32) }
`
    expect(errors(source)).toEqual([
      "1:6 enum 'Never' has no variants",
      "2:17 unknown type 'Nope'",
      "3:25 Rgb: field 'r' is declared twice",
      "4:1 type 'List' contains itself: a type can only refer to itself through a pointer or a slice",
      "6:1 type 'List2' contains itself: a type can only refer to itself through a pointer or a slice",
      '7:16 an enum payload cannot hold a function yet: (u32) -> u32, in Fn',
    ])
  })

  test('a type parameter cannot take a variant\'s name (E9)', () => {
    expect(errors('enum Color { Red }\nfunc id(comptime Red: type, x: Red) -> Red => x\nfunc Box(comptime Red: type) -> type => (v: Red)\n')).toEqual([
      // A generic type's parameters are checked first (pass 1).
      "3:10 type parameter 'Red' has the name of a variant declared in this module",
      "2:9 type parameter 'Red' has the name of a variant declared in this module",
    ])
  })

  test('a variant is no type, no enum is optional, and no terminated array holds one (E10 to E12)', () => {
    const source = `${COLOR}type Cell = (e: E, n: u16)
enum E { A, B(u8) }
func f(c: Red) -> u32 => 1
func g(c: ?Color) -> u32 => 1
func h(p: *[!]Color, q: *[!]Cell, r: *[2]*[!]Color) -> u32 => 1
func i(q: *[!]u8) -> u32 => 1
func j(p: *[!]Later) -> u32 => 1
type Later = [2]E
`
    expect(errors(source)).toEqual([
      "12:11 'Red' is a variant of Color, not a type: write Color",
      '13:11 cannot make Color optional: only a pointer or a slice has a none',
      '14:11 *[!]Color: the elements of a terminated array are integers or pointers, which end it where they are zero',
      '14:25 *[!]Cell: the elements of a terminated array are integers or pointers, which end it where they are zero',
      '14:42 *[!]Color: the elements of a terminated array are integers or pointers, which end it where they are zero',
      '16:11 *[!]Later: the elements of a terminated array are integers or pointers, which end it where they are zero',
    ])
  })

  test('a def is a number or a bool, never a variant (E13)', () => {
    expect(errors(`${COLOR}def c = Red\ndef g = Grey(3)\n`)).toEqual([
      '10:1 def value must be a number or a bool: Red is a value of the enum Color; use a global',
      '11:1 def value must be a number or a bool: Grey(3) is a value of the enum Color; use a global',
    ])
    // That is its one error: each use of it, typed or not, is a refused value.
    expect(errors(`${COLOR}def k = Red\ndef j = Red\nfunc f() -> u32 {\n  let a: Color = k\n  let b: u32 = j\n  return j + 1\n}\n`)).toEqual([
      '10:1 def value must be a number or a bool: Red is a value of the enum Color; use a global',
      '11:1 def value must be a number or a bool: Red is a value of the enum Color; use a global',
    ])
  })

  test('the type limit counts an enum, its variants and its fields (E8)', () => {
    // 65535 unit variants, and the enum: 65536 parts, which is the limit
    const variants = (n: number) => Array.from({ length: n }, (_, i) => `V${i}`).join(' ')
    expect(errors(`enum Big { ${variants(65535)} }\n`)).toEqual([])
    expect(errors(`enum Big { ${variants(65536)} }\n`)).toEqual(["1:1 type 'Big' is too large: written out in full it has more than 65536 parts"])
  }, 60000)
})

describe('enum values', () => {
  test('unit variants and constructors, by position, by name and mixed', () => {
    const source = `${COLOR}func paint(level: u8, r: u8, g: u8) -> [4]Color => [Red, Grey(level), Rgb(r, b: 0, g: 0), Rgb(g:, r: 1, b: 2)]
global last: Color = Rgb(1, 2, 3)
global red: Color = Red
`
    expect(errors(source)).toEqual([])
  })

  test('what a constructor is told (E14 to E18)', () => {
    const source = `${COLOR}enum Color2 { Rgb2(r: u8, g: u8, b: u8), Grey2(u8) }
func a() -> Color => Red()
func b() -> Color => Rgb
func c() -> Color => Rgb(1)
func d() -> Color => Rgb(1, 2, x: 3)
func e() -> Color => Rgb(1, r: 2, g: 3)
func f(x: i32) -> Color => Rgb(x, 2, 3)
func g() -> Color => Grey(level: 3)
func h() -> Color2 => Grey2(level: 3)
func i() -> Color => Color
func j() -> Color => Color(1)
func k() -> u32 => Purple(1)
`
    expect(errors(source)).toEqual([
      '11:22 Red is a unit variant: write Red, without parentheses',
      '12:22 Rgb carries a payload: write Rgb(r, g, b)',
      '13:22 Rgb expects 3 fields, got 1: no value for g and b',
      "14:32 field 'x' not found in Rgb, whose fields are r, g and b",
      "15:29 Rgb: field 'r' is given twice",
      '16:32 field r: cannot assign i32 to u8',
      "17:27 field 'level' not found in Grey, whose only field is b",
      "18:29 field 'level' not found in Grey2, whose fields have no names: give the values by position",
      "19:22 'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)",
      "20:22 'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)",
      "21:20 unknown identifier 'Purple'",
    ])
  })

  test('a value is no struct: no members, no destructuring (E23, E24)', () => {
    const source = `${COLOR}func mem(c: Color) -> u8 => c.r
func des(c: Color) -> u32 {
  let (a, b) = c
  return 1
}
`
    expect(errors(source)).toEqual([
      "10:29 no field 'r' on type Color: take a variant apart with if let",
      '12:7 cannot destructure non-tuple type: Color',
    ])
  })

  test('== and != compare the enums of unit variants (E19)', () => {
    const source = `${COLOR}enum Dir { North, East, South, West }
func is_north(d: Dir) -> bool => d == North
func ne(d: Dir, e: Dir) -> bool => d != e
func eqc(a: Color, b: Color) -> bool => a == b
`
    expect(errors(source)).toEqual(["13:41 '==' cannot be applied to Color and Color: an enum with a payload is compared with if let"])
  })

  test('no other operator, builtin, index, count or condition takes an enum (E20)', () => {
    const source = `enum Dir { North, East, South, West }
func plus(d: Dir) -> u32 { let x = d + 1
 return 0 }
func lt(d: Dir, e: Dir) -> bool => d < e
func neg(d: Dir) -> u32 { let x = -d
 return 0 }
func not(d: Dir) -> bool => !d
func inv(d: Dir) -> u32 { let x = ~d
 return 0 }
func cmp(d: Dir) { d += 1 }
func it(d: Dir) { for i in d { } }
func cond(d: Dir) -> u32 => if d { 1 } else { 0 }
`
    expect(errors(source)).toEqual([
      "2:36 '+' cannot be applied to Dir and int(1)",
      "4:36 '<' cannot be applied to Dir and Dir",
      "5:35 '-' needs a number, not Dir",
      "7:30 operand of '!' must be bool, not Dir",
      "8:35 '~' needs an integer, not Dir",
      "10:20 '+=' cannot be applied to Dir and int(1)",
      '11:28 cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array',
      '12:32 condition must be bool, not Dir',
    ])
  })

  test('no cast takes or gives an enum; pointers to enums cast as any pointer (E21, E22)', () => {
    const source = `${COLOR}enum Dir { North, East }
func a(c: Color) -> u32 => c as u32
func b() -> Dir => 3 as Dir
func c(c: Color) -> Color => c as Color
func tag_of(p: *Color) -> u8 => (p as *u8).*
func at(a: u32) -> *Color => a as *Color
func bytes(p: *mut Color) -> [*]mut u8 => p as [*]mut u8
`
    expect(errors(source)).toEqual([
      '11:28 cannot cast Color to u32: an enum is no number; take it apart with if let',
      '12:20 cannot cast i32 to Dir: an enum value is made by naming its variant',
    ])
  })

  test('an argument that names a variant is a value, not a type', () => {
    // The calls fail (too many arguments); the names in them are still
    // recorded as uses, and are said as values.
    const source = `${COLOR}enum Paint { None, Solid(Color), Mix(Color, Color) }
func show(p: Paint) -> u32 => 1
func g() -> u32 => show(Solid(Red), 1)
func h() -> u32 => show((Red, Blue), 1)
func id(comptime T: type, x: T) -> T => x
func i() -> Color => id(Red, 1)
`
    const result = check(source)
    expect(errors(source)).toEqual([
      "12:20 'show' expected 1 argument, got 2",
      "13:20 'show' expected 1 argument, got 2",
      '13:25 argument 1: cannot assign (Color, Color) to Paint',
      "15:25 argument 1 of 'id' must be a type: T is a type parameter",
    ])
    const uses = (name: string, line: number) => {
      const lineStart = source.split('\n').slice(0, line - 1).join('\n').length + 1
      const at = source.indexOf(name, lineStart)
      return result.symbolRefs.has(at)
    }
    expect([uses('Solid', 12), uses('Red', 12), uses('Red', 13), uses('Blue', 13)]).toEqual([true, true, true, true])
  })

  test('a type name is a method call\'s receiver where the parameter is a type', () => {
    const source = `${COLOR}type Point = (x: i32, y: i32)
func size(comptime T: type) -> u32 => sizeof(T)
func light(c: Color) -> u8 => 1
func length(p: Point) -> i32 => p.x
func a() -> u32 => Point.size()
func b() -> u32 => Color.size()
func c() -> u8 => Red.light()
func d() -> u8 => Color.light()
func e() -> i32 => Point.length()
`
    expect(errors(source)).toEqual([
      "17:19 'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)",
      "18:20 'Point' is a type; a type can only be passed for a comptime parameter",
    ])
  })

  test('an enum is a type argument, and a generic constructs no value of its type parameter', () => {
    const source = `${COLOR}func first_or(comptime T: type, xs: []T, d: T) -> T => xs[0] ?? d
func make(comptime T: type) -> T => T(1, 2)
func f(cs: []Color) -> Color => first_or(cs, Blue)
func g() -> Color => make(Color)
`
    expect(errors(source)).toEqual([
      '11:37 T is not a struct or tuple type: it has no constructor; to convert a number write x as T',
    ])
  })

  test('two enums alike are one type, whatever their names; unlike, two', () => {
    const source = `enum A { X, Y(u8) }
type B = A
func f(a: A) -> B => a
`
    expect(errors(source)).toEqual([])
  })
})

describe('if let and elif let chains on an enum', () => {
  test('every pattern form, and a chain that names every variant', () => {
    const source = `${COLOR}func red_part(c: Color) -> u8 => if let Red = c { 255 } elif let Rgb(r, _, _) = c { r } elif let Grey(b) = c { b } else { 0 }
func light(c: Color) -> u8 => if let Red = c {
  128
} elif let Blue = c {
  128
} elif let Green = c {
  128
} elif let Rgb(r:, g:, b:) = c {
  max(r, max(g, b))
} elif let Hsl(l:) = c {
  l
} elif let Grey(b) = c {
  b
} elif let Darker(c: inner) = c {
  light(inner.*) / 2
}
func any(c: Color) -> u8 => if let Rgb = c { 1 } else { 2 }
`
    expect(errors(source)).toEqual([])
  })

  test('a chain that misses a variant needs an else for its value or its return', () => {
    expect(errors(`${COLOR}func f(c: Color) -> u8 => if let Red = c { 1 } elif let Grey(b) = c { b }\n`)).toEqual([
      "10:27 this if has a value only where one of its branches runs, and it takes no 'Blue', 'Green', 'Rgb', 'Hsl', 'Darker': add an elif let for each, or an else",
    ])
    expect(errors(`${COLOR}func f(c: Color) -> u8 {\n  if let Red = c { return 1 } elif let Grey(b) = c { return b }\n}\n`)).toEqual([
      "10:1 a block body returns with 'return x'; for a single expression write '=> x'",
    ])
  })

  test('a chain is complete only where each branch takes the same variable apart', () => {
    expect(errors(`enum D { A, B }
func f(d: D, e: D) -> u32 => if let A = d { 1 } elif let B = e { 2 }
func g(d: D) -> u32 => if let A = d { 1 } elif d == B { 2 }
func h(d: D) -> u32 => if let A = d { 1 } elif let A = d { 2 }
`)).toEqual([
      '2:30 cannot assign () to u32',
      '3:24 cannot assign () to u32',
      "4:24 this if has a value only where one of its branches runs, and it takes no 'B': add an elif let for it, or an else",
    ])
  })

  test('a branch that names a variant an earlier one names never runs, and is told so', () => {
    const { warnings } = check(`enum Opt { None, Some(v: u32) }
export func f(o: Opt) -> u32 => if let Some(x) = o { x } elif let Some(y) = o { y + 1 } elif let None = o { 0 }
`)
    expect(warnings.map((w) => w.message)).toEqual(["'Some' is taken by an earlier branch: this one never runs"])
  })

  test('each refused pattern is one error, and its names say nothing more (E26 to E38)', () => {
    const source = `${COLOR}enum Color2 { Rgb2(r: u8, g: u8, b: u8), Grey2(u8) }
func errs(c: Color, n: u8) -> u8 {
  if let North = c { return 1 }
  if let Rgb(r, b:) = c { return r }
  if let Rgb(r, g) = c { return r + g }
  if let Red(x) = c { return x }
  if let Hsl(x: q) = c { return q }
  if let Hsl(h:, h:) = c { return h }
  if let Darker(c) = c { return 3 }
  if let Grey(n) = c { return n }
  return 0
}
func pos(c: Color2) -> u8 => if let Grey2(level: x) = c { x } else { 0 }
`
    expect(errors(source)).toEqual([
      "12:3 Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker",
      '13:3 a variant pattern takes its parts all by position or all by name',
      '14:3 Rgb has 3 fields, but the pattern has 2: give each a name or _',
      '15:3 Red is a unit variant: its pattern is Red, without parentheses',
      "16:3 field 'x' not found in Hsl, whose fields are h, s and l",
      "17:3 Hsl: field 'h' is given twice",
      "18:3 'c' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 11:11)",
      "19:3 'n' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 11:21)",
      "22:30 field 'level' not found in Grey2, whose fields have no names: give the parts by position",
    ])
  })

  test('a part of a variant pattern is a name or _: a value there is a syntax error', () => {
    expect(() => check(`${COLOR}func f(c: Color) -> u8 => if let Grey(0) = c { 1 } else { 0 }\n`)).toThrow('Expected "_" or "a".."z"')
  })

  test('the names of a refused pattern are refused values in every use', () => {
    const source = `${COLOR}func take(x: u8) -> u8 => x
func f(c: Color) -> u8 {
  let total: u8 = 0
  if let Rgb(k, b:) = c {
    total = k
    total += k
    return take(k) + k
  }
  return total
}
`
    expect(errors(source)).toEqual(['13:3 a variant pattern takes its parts all by position or all by name'])
  })

  test('#51: a variant pattern on a value that is no enum is an error', () => {
    const source = `func g(x: u32) -> u32 => if let Foo = x { 1 } elif let Bar(y) = x { y } else { 2 }
func h(p: *Color) -> u8 => if let Grey(b) = p { b } else { 0 }
${COLOR}`
    expect(errors(source)).toEqual([
      '1:26 cannot take u32 apart with the variant pattern Foo: only an enum has variants',
      '1:47 cannot take u32 apart with the variant pattern Bar: only an enum has variants',
      '2:28 cannot take *Color apart with the variant pattern Grey: take apart what it points to, p.*',
    ])
  })

  test('a variant pattern on a subject whose type is unknown or declared twice says nothing more', () => {
    // The unknown type is the one error, and so is the name declared twice
    expect(errors('func f(c: Colour) -> u32 => if let Red = c { 1 } elif let Blue = c { 2 } else { 0 }\nfunc g(c: Colour) -> u8 => if let Rgb(r, g, b) = c { r } elif let Hsl(h, s, l) = c { h } else { 0 }\n')).toEqual([
      "1:11 unknown type 'Colour'",
      "2:11 unknown type 'Colour'",
    ])
    expect(errors('type P = (x: u32)\nenum P { A, B }\nfunc f(p: P) -> u32 => if let A = p { 1 } elif let B = p { 2 } else { 0 }\nfunc g(p: P) -> u32 => if let A = p { 1 } else { 0 }\n')).toEqual([
      "2:6 'P' is already declared (first declared at 1:6)",
    ])
    expect(errors('type Vec = (a: u32)\nfunc Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)\nfunc f(v: *Vec(u32), w: Vec) -> u32 => v.len + w.a\n')).toEqual([
      "2:6 'Vec' is already declared (first declared at 1:6)",
    ])
  })

  test("a type's name as a value is one error wherever a constant is wanted", () => {
    expect(errors(`${COLOR}type Point = (x: f32, y: f32)
global origin: Point = Point
global pair: (Point, u32) = (Point, 1)
data corners: *[1]Point = [Point]
def unit = Point
global shade: Color = Color
func a() -> *Point => &Point
func b(ps: []Point) -> []Point => ps[Point..]
`).map((e) => e.replace(/ — .*/, ''))).toEqual([
      "11:24 'Point' is a type; a type can only be passed for a comptime parameter",
      "12:30 'Point' is a type; a type can only be passed for a comptime parameter",
      "13:28 'Point' is a type; a type can only be passed for a comptime parameter",
      "14:12 'Point' is a type; a type can only be passed for a comptime parameter",
      "15:23 'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)",
      "16:24 'Point' is a type; a type can only be passed for a comptime parameter",
      "17:38 'Point' is a type; a type can only be passed for a comptime parameter",
    ])
  })

  test('a name bound twice in one pattern is refused, and declared once as a refused value', () => {
    const source = `${COLOR}func f(c: Color) -> u8 => if let Rgb(r, r, _) = c { r + 1 } else { 0 }
func g(c: Color) -> u8 => if let Hsl(h:, s: h) = c { h } else { 0 }
func h(c: Color) -> u8 => if let Hsl(h, s: h) = c { h } else { 0 }
`
    expect(errors(source)).toEqual([
      "10:27 'r' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 10:38)",
      "11:27 'h' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 11:38)",
      '12:27 a variant pattern takes its parts all by position or all by name',
    ])
  })

  test('a part named as a variable in scope is that one error, and its uses are its own', () => {
    const source = `${COLOR}func f(b: [2]u8, c: Color) -> bool => if let Grey(b) = c { b == 1 } else { false }
func h(c: Color) -> bool {
  let r: [2]u8 = [1, 2]
  return if let Rgb(r:, g:, b:) = c { r + g + b == 3 } else { false }
}
`
    expect(errors(source)).toEqual([
      "10:39 'b' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 10:8)",
      "13:10 'r' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 12:7)",
    ])
  })

  test('a chain whose every branch returns returns, with every variant handled', () => {
    const source = `enum Dir { North, East, South, West }
func code(d: Dir) -> u32 {
  if let North = d {
    return 1
  } elif let East = d {
    return 2
  } elif let South = d {
    return 3
  } elif let West = d {
    return 3
  }
}
`
    expect(errors(source)).toEqual([])
  })

  test('a variant pattern in a generic is checked where it is declared: a type parameter has no variants', () => {
    const source = `${COLOR}func pick(comptime T: type, x: T) -> u32 => if let Red = x { 1 } else { 0 }
func a(c: Color) -> u32 => pick(c)
func b(n: u32) -> u32 => pick(n)
`
    expect(errors(source)).toEqual(['10:45 cannot take T apart with the variant pattern Red: only an enum has variants'])
  })
})

describe('if let and elif let on an enum', () => {
  test('each pattern form', () => {
    const source = `${COLOR}func grey_of(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(g:) = c { g } else { 0 }
func red(c: Color) -> bool => if let Red = c { true } else { false }
func at(p: *Color) -> bool => if let Rgb = p.* { true } else { false }
func parts(c: Color) -> u8 => if let Hsl(h, _, l) = c { h + l } else { 0 }
`
    expect(errors(source)).toEqual([])
  })

  test('what an if let is told (E27, E28, E38 to E40)', () => {
    const source = `${COLOR}type P = (x: i32, y: i32)
func f(c: Color, x: u32, p: P) -> u32 {
  if let c2 = c { return 1 }
  if let Foo = x { return 2 }
  if let P(a, b) = p { return 3 }
  if let Grey(c) = c { return 5 }
  if let North = c { return 6 }
  return 0
}
`
    expect(errors(source)).toEqual([
      '12:3 if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c',
      '13:3 cannot take u32 apart with the variant pattern Foo: only an enum has variants',
      '14:3 if let cannot compare a struct pattern yet: take it apart with let (a, b) = p',
      "15:3 'c' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 11:8)",
      "16:3 Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker",
    ])
  })

  test('a value that needs its index checked is not resolved by a variant pattern', () => {
    const source = `${COLOR}func f(xs: []Color, i: u32) -> u8 {
  if let Grey(b) = xs[i] { return b }
  if let c = xs[i] { if let Grey(b) = c { return b } }
  return 0
}
`
    expect(errors(source)).toEqual(["11:23 runtime index on []Color requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
  })
})

// === The wasm an enum compiles to ===

function wat(source: string): string {
  const parsed = parse(source)
  if (parsed.errors.length > 0) throw new Error(`Parse error: ${parsed.errors[0].message}`)
  const result = typecheck(parsed.module!, { source })
  if (result.errors.length > 0) throw new Error(`Check error: ${result.errors.map((e) => e.message).join('; ')}`)
  return moduleToWat(parsed.module!, result)
}

// One function or global of a module's WAT, as the compiler writes it, its
// lines trimmed
function watOf(source: string, start: string): string {
  const text = wat(source)
  const at = text.indexOf(start)
  if (at < 0) throw new Error(`no ${start} in\n${text}`)
  let depth = 0
  for (let i = at; i < text.length; i++) {
    if (text[i] === '(') depth++
    else if (text[i] === ')' && --depth === 0) return text.slice(at, i + 1).split('\n').map((l) => l.trim()).join('\n')
  }
  throw new Error('unbalanced')
}

async function binary(source: string): Promise<Uint8Array> {
  const { default: wabt } = await import('wabt')
  const module = (await wabt()).parseWat('test.wat', wat(source), { multi_value: true, bulk_memory: true })
  module.validate()
  const { buffer } = module.toBinary({})
  module.destroy()
  return buffer
}

async function instance(source: string, imports: WebAssembly.Imports = {}): Promise<Record<string, unknown>> {
  const { instance } = await WebAssembly.instantiate(await binary(source), imports)
  return instance.exports as Record<string, unknown>
}

const lines = (...ls: string[]) => ls.join('\n')

// The check of a pointer from the host: what it points at, `bytes` from the
// address `p`, lies in memory, and it is not 0
const outside = (p: string, bytes: string) => `(i64.gt_u (i64.add (i64.extend_i32_u ${p}) ${bytes}) (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16)))`
const pointing = (p: string, bytes: string) => `(if (i32.or (i32.eqz ${p}) ${outside(p, bytes)}) (then (unreachable)))`

describe('an enum in registers (3.1 to 3.4)', () => {
  const SOURCE = `${COLOR}${JSON_ENUM}type Point = (x: f32, y: f32)
enum Shape { Dot(Point), Circle(at: Point, r: f32), Path([]Point) }
enum Paint { None, Solid(Color), Mix(Color, Color) }
enum Dir { North, East, South, West }
export func grey(level: u8) -> Color => Grey(level)
export func red() -> Color => Red
export func number(x: f64) -> Json => Number(x)
export func flag(b: bool) -> Json => Boolean(b)
export func text(s: []u8) -> Json => String(s)
export func disk(p: Point, r: f32) -> Shape => Circle(p, r)
func make_color() -> Color => Grey(3)
func make_point() -> Point => (1.0, 2.0)
export func solid() -> Paint => Solid(make_color())
export func dot() -> Shape => Dot(make_point())
export func is_north(d: Dir) -> bool => d == North
global last: Json = Number(1.5)
global start: Shape = Dot((1.0, 2.0))
global null_json: Json = Null
enum M { A(i32), B(f64) }
global minus: M = A(-1)
`

  test('building a variant: its tag, its payload in its slots, zeros', () => {
    expect(watOf(SOURCE, '(func $grey')).toBe(lines('(func $grey (param $level i32) (result i32 i32 i32 i32)', '(i32.const 5) (local.get $level) (i32.const 0) (i32.const 0)', ')'))
    expect(watOf(SOURCE, '(func $red')).toBe(lines('(func $red  (result i32 i32 i32 i32)', '(i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)', ')'))
    expect(watOf(SOURCE, '(func $number')).toBe(lines('(func $number (param $x f64) (result i32 i64 i32)', '(i32.const 2) (i64.reinterpret_f64 (local.get $x)) (i32.const 0)', ')'))
    expect(watOf(SOURCE, '(func $flag')).toBe(lines('(func $flag (param $b i32) (result i32 i64 i32)', '(i32.const 1) (i64.extend_i32_u (local.get $b)) (i32.const 0)', ')'))
    expect(watOf(SOURCE, '(func $text')).toBe(lines('(func $text (param $s_ptr i32) (param $s_len i32) (result i32 i64 i32)', '(i32.const 3) (i64.extend_i32_u (local.get $s_ptr)) (local.get $s_len)', ')'))
    expect(watOf(SOURCE, '(func $disk')).toBe(lines('(func $disk (param $p_x f32) (param $p_y f32) (param $r f32) (result i32 i32 i32 f32)', '(i32.const 1) (i32.reinterpret_f32 (local.get $p_x)) (i32.reinterpret_f32 (local.get $p_y)) (local.get $r)', ')'))
    expect(watOf(SOURCE, '(func $is_north')).toBe(lines('(func $is_north (param $d i32) (result i32)', '(i32.eq (local.get $d) (i32.const 0))', ')'))
  })

  test('a payload computed whole goes through scratch locals only where a value is converted', () => {
    expect(watOf(SOURCE, '(func $solid')).toBe(lines('(func $solid  (result i32 i32 i32 i32 i32 i32 i32 i32 i32)', '(i32.const 1) (call $make_color) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)', ')'))
    expect(watOf(SOURCE, '(func $dot')).toBe(lines(
      '(func $dot  (result i32 i32 i32 f32)',
      '(local $__tmp_0 f32)',
      '(local $__tmp_1 f32)',
      '(i32.const 0) (call $make_point)',
      '(local.set $__tmp_1)',
      '(local.set $__tmp_0)',
      '(i32.reinterpret_f32 (local.get $__tmp_0)) (i32.reinterpret_f32 (local.get $__tmp_1)) (f32.const 0)',
      ')',
    ))
  })

  test('a global holds the exact bits a value has at run time', () => {
    const text = wat(SOURCE)
    const globals = text.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('(global'))
    expect(globals).toEqual([
      '(global $last_tag (mut i32) (i32.const 2))',
      '(global $last_0 (mut i64) (i64.const 4609434218613702656))',
      '(global $last_1 (mut i32) (i32.const 0))',
      '(global $start_tag (mut i32) (i32.const 0))',
      '(global $start_0 (mut i32) (i32.const 1065353216))',
      '(global $start_1 (mut i32) (i32.const 1073741824))',
      '(global $start_2 (mut f32) (f32.const 0))',
      '(global $null_json_tag (mut i32) (i32.const 0))',
      '(global $null_json_0 (mut i64) (i64.const 0))',
      '(global $null_json_1 (mut i32) (i32.const 0))',
      '(global $minus_tag (mut i32) (i32.const 0))',
      '(global $minus_0 (mut i64) (i64.const 4294967295))',
    ])
  })

  test('an enum costs nothing: the same module as its registers written out', async () => {
    const same = async (a: string, b: string) => expect(Buffer.from(await binary(a)).equals(Buffer.from(await binary(b)))).toBe(true)
    await same(`${COLOR}export func grey(level: u8) -> Color => Grey(level)\n`, 'export func grey(level: u8) -> (u32, u32, u32, u32) => (5, level, 0, 0)\n')
    await same('enum M { A(i32), B(f64) }\nexport global g: M = A(-1)\n', 'export global g_tag: u32 = 0\nexport global g_0: u64 = 4294967295\n')
  })

  test('a host reads one value one way: the global and the result of A(-1) hold the same bits', async () => {
    const exports = await instance('enum M { A(i32), B(f64) }\nexport global g: M = A(-1)\nexport func h(x: i32) -> M => A(x)\n')
    const g0 = (exports.g_0 as WebAssembly.Global).value
    const [tag, slot] = (exports.h as (x: number) => [number, bigint])(-1)
    expect([tag, slot, g0]).toEqual([0, 4294967295n, 4294967295n])
  })

  test('a payload the compiler works out is folded to constants in a global, whatever its slot', async () => {
    const source = `${COLOR}enum M { A(i32), B(f64), L(u128), U(u32) }
type Px = (c: Color, a: u8)
enum Paint { None, Solid(Color) }
def k = 7
export global c: Color = Grey(3 + 4)
export global a: M = A(k * -1000)
export global f: M = B(1.5 * 2.0)
export global w: M = L(1:u128 << 100)
export global s: M = U(sizeof(u32))
export global px: Px = Px(Grey(1 + 1), 2)
export global p: Paint = Solid(Grey(k + 1))
export global xs: [2]Color = [Grey(0x0f & 0x3), Red]
def k32 = 5:u32
data buf = [1:u8, 2, 3]
export global ps: M = U((sizeof(u32)))
export global pl: M = L((buf.len))
export global pk: M = B(((k32)) to f64)
export global pa: M = L((5:u32))
export global plain: u64 = (sizeof(u32))
export global wide: u128 = ((k32))
export global sum: u64 = (sizeof(u32) + 116)
export global sums: [2]i64 = [(0 - 1), (sizeof(u32) + 116) as i64]
export global ps2: M = L((sizeof(u32) + 1))
`
    const globals = wat(source).split('\n').filter((l) => l.trim().startsWith('(global'))
    // Each initializer is one constant instruction
    for (const g of globals) expect(g).toMatch(/^ *\(global \$\S+ \(mut [if](32|64)\) \([if](32|64)\.const [^\s()]+\)\)$/)
    const exports = await instance(source)
    const value = (name: string) => (exports[name] as WebAssembly.Global).value
    expect(['c_tag', 'c_0', 'a_tag', 'a_0', 'f_0', 'w_tag', 'w_0', 'w_1', 's_0', 'px_c_0', 'px_a', 'p_tag', 'p_0', 'p_1', 'xs_0_0'].map(value))
      .toEqual([5, 7, 0, 4294960296n, 0x4008000000000000n, 2, 0n, 1n << 36n, 4n, 2, 2, 1, 5, 8, 3])
    // Parentheses are their value, which widens as it would without them.
    expect(['ps_0', 'pl_0', 'pl_1', 'pk_0', 'pa_0', 'plain', 'wide_0', 'wide_1'].map(value))
      .toEqual([4n, 3n, 0n, 0x4014000000000000n, 5n, 4n, 5n, 0n])
    // ...also where they widen as a whole, a sum in parentheses
    expect(['sum', 'sums_0', 'sums_1', 'ps2_0', 'ps2_1'].map(value)).toEqual([120n, -1n, 120n, 5n, 0n])
  })

  test('enums in structs, arrays, instances and branches are their registers', () => {
    const source = `${COLOR}type Px = (c: Color, a: u8)
export func col(p: Px) -> Color => p.c
func id(comptime T: type, x: T) -> T => x
export func viaid(c: Color) -> Color => id(c)
`
    expect(watOf(source, '(func $col')).toBe(lines(
      '(func $col (param $p_c_tag i32) (param $p_c_0 i32) (param $p_c_1 i32) (param $p_c_2 i32) (param $p_a i32) (result i32 i32 i32 i32)',
      '(local.get $p_c_tag) (local.get $p_c_0) (local.get $p_c_1) (local.get $p_c_2)',
      ')',
    ))
    // An instance's name spells its enum argument's structure.
    expect(wat(source)).toContain('(func $id<enum<Red|Blue|Green|Rgb<r:u8|g:u8|b:u8>|')
  })
})

describe('an enum in memory (4.1 to 4.6)', () => {
  const SOURCE = `${COLOR}enum Dir { North, East, South, West }
type Pixel = (c: Color, a: u8)
export func load(p: *Color) -> Color => p.*
export func load_dir(p: *Dir) -> Dir => p.*
export func put(p: *mut Color, k: u8) { p.* = Grey(k) }
export func copy(p: *mut Color, c: Color) { p.* = c }
export func load_px(q: *Pixel) -> Pixel => q.*
export func store_px(q: *mut Pixel, px: Pixel) { q.* = px }
export func put_px(q: *mut Pixel, k: u8) { q.* = Pixel(Grey(k), 9) }
func make_px() -> Pixel => Pixel(Rgb(1, 2, 3), 4)
export func call_px(q: *mut Pixel) { q.* = make_px() }
export func clear(xs: *mut [4]Color) { xs[..] = Red }
export func greys(xs: *mut [4]Color, k: u8) { xs[..] = Grey(k) }
export func fill(xs: *mut [4]Color, c: Color) { xs[..] = c }
export func zero(p: *mut Color) { p.* = Red }
export func size() -> u32 => sizeof(Color) + sizeof(Pixel) * 10
export memory 1
`

  const LOAD = [
    '(local.tee $__tmp_0 (i32.load8_u (local.get $p)))',
    '(if (result i32 i32 i32) (i32.eq (local.get $__tmp_0) (i32.const 3))',
    '(then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))',
    '(else (if (result i32 i32 i32) (i32.eq (local.get $__tmp_0) (i32.const 4))',
    '(then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))',
    '(else (if (result i32 i32 i32) (i32.eq (local.get $__tmp_0) (i32.const 5))',
    '(then (i32.load8_u offset=1 (local.get $p)) (i32.const 0) (i32.const 0))',
    '(else (if (result i32 i32 i32) (i32.eq (local.get $__tmp_0) (i32.const 6))',
    '(then (i32.load offset=1 (local.get $p)) (i32.const 0) (i32.const 0))',
    '(else (i32.const 0) (i32.const 0) (i32.const 0)))))))))',
  ]
  const STORE = (p: string, reg: (n: string) => string) => [
    `(i32.store8 (local.get ${p}) ${reg('tag')})`,
    `(if (i32.eq ${reg('tag')} (i32.const 3))`,
    `(then (i32.store8 offset=1 (local.get ${p}) ${reg('0')}) (i32.store8 offset=2 (local.get ${p}) ${reg('1')}) (i32.store8 offset=3 (local.get ${p}) ${reg('2')}))`,
    `(else (if (i32.eq ${reg('tag')} (i32.const 4))`,
    `(then (i32.store8 offset=1 (local.get ${p}) ${reg('0')}) (i32.store8 offset=2 (local.get ${p}) ${reg('1')}) (i32.store8 offset=3 (local.get ${p}) ${reg('2')}))`,
    `(else (if (i32.eq ${reg('tag')} (i32.const 5))`,
    `(then (i32.store8 offset=1 (local.get ${p}) ${reg('0')}))`,
    `(else (if (i32.eq ${reg('tag')} (i32.const 6))`,
    `(then (i32.store offset=1 (local.get ${p}) ${reg('0')})))))))))`,
  ]

  test('what the host passes is checked in the function it calls, which then calls the export', () => {
    expect(watOf(SOURCE, '(func $copy%entry')).toBe(lines(
      '(func $copy%entry (param i32) (param i32) (param i32) (param i32) (param i32)',
      pointing('(local.get 0)', '(i64.const 5)'),
      `(if (i32.eq (local.get 1) (i32.const 6)) (then ${pointing('(local.get 2)', '(i64.const 5)')}))`,
      '(call $copy (local.get 0) (local.get 1) (local.get 2) (local.get 3) (local.get 4))',
      ')',
    ))
    expect(wat(SOURCE)).toContain('(export "copy" (func $copy%entry))')
  })

  test('a load reads the tag, then the fields of the variant it names', () => {
    expect(watOf(SOURCE, '(func $load ')).toBe(lines('(func $load (param $p i32) (result i32 i32 i32 i32)', '(local $__tmp_0 i32)', ...LOAD, ')'))
    expect(watOf(SOURCE, '(func $load_dir')).toBe(lines('(func $load_dir (param $p i32) (result i32)', '(i32.load8_u (local.get $p))', ')'))
  })

  test('a store writes the tag and that variant\'s fields, never the padding', () => {
    expect(watOf(SOURCE, '(func $put ')).toBe(lines('(func $put (param $p i32) (param $k i32)', '(i32.store8 (local.get $p) (i32.const 5))', '(i32.store8 offset=1 (local.get $p) (local.get $k))', ')'))
    expect(watOf(SOURCE, '(func $copy')).toBe(lines(
      '(func $copy (param $p i32) (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32)',
      ...STORE('$p', (n) => `(local.get $c_${n})`),
      ')',
    ))
  })

  test('a struct that holds an enum is loaded and stored part by part', () => {
    expect(watOf(SOURCE, '(func $load_px')).toBe(lines(
      '(func $load_px (param $q i32) (result i32 i32 i32 i32 i32)',
      '(local $__tmp_0 i32)',
      ...LOAD.map((l) => l.replaceAll('$p)', '$q)')).map((l, i, all) => (i === all.length - 1 ? `${l} (i32.load8_u offset=5 (local.get $q))` : l)),
      ')',
    ))
    expect(watOf(SOURCE, '(func $store_px')).toBe(lines(
      '(func $store_px (param $q i32) (param $px_c_tag i32) (param $px_c_0 i32) (param $px_c_1 i32) (param $px_c_2 i32) (param $px_a i32)',
      ...STORE('$q', (n) => `(local.get $px_c_${n})`),
      '(i32.store8 offset=5 (local.get $q) (local.get $px_a))',
      ')',
    ))
    expect(watOf(SOURCE, '(func $put_px')).toBe(lines(
      '(func $put_px (param $q i32) (param $k i32)',
      '(i32.store8 (local.get $q) (i32.const 5))',
      '(i32.store8 offset=1 (local.get $q) (local.get $k))',
      '(i32.store8 offset=5 (local.get $q) (i32.const 9))',
      ')',
    ))
    const temps = ['tag', '0', '1', '2'].map((n, i) => [n, `(local.get $__tmp_${i})`])
    expect(watOf(SOURCE, '(func $call_px')).toBe(lines(
      '(func $call_px (param $q i32)',
      ...[0, 1, 2, 3, 4].map((i) => `(local $__tmp_${i} i32)`),
      '(call $make_px)',
      ...[4, 3, 2, 1, 0].map((i) => `(local.set $__tmp_${i})`),
      ...STORE('$q', (n) => Object.fromEntries(temps)[n]),
      '(i32.store8 offset=5 (local.get $q) (local.get $__tmp_4))',
      ')',
    ))
  })

  test('a range fill of enums is a loop of stores, or one memory.fill for a variant of zeros', () => {
    const clear = watOf(SOURCE, '(func $clear')
    expect(clear).toContain('(memory.fill (local.get $xs) (i32.const 0) (i32.const 20))')
    const greys = watOf(SOURCE, '(func $greys')
    expect(greys).toMatch(/\(local\.get \$k\)\n\(local\.set \$__tmp_0\)\n\(block/)
    expect(greys).toMatch(/\(i32\.store8 \(local\.get \$__bulk_p_\d+\) \(i32\.const 5\)\)\n\(i32\.store8 offset=1 \(local\.get \$__bulk_p_\d+\) \(local\.get \$__tmp_0\)\)/)
  })

  test('the bytes a store leaves, and a tag stored in its width', async () => {
    const exports = await instance(SOURCE)
    const memory = new Uint8Array((exports.memory as WebAssembly.Memory).buffer)
    const call = (name: string, ...args: (number | bigint)[]) => (exports[name] as (...a: (number | bigint)[]) => unknown)(...args)
    // Red stored over Rgb(1, 2, 3) leaves the bytes of the payload.
    call('copy', 100, 3, 1, 2, 3)
    call('zero', 100)
    expect([...memory.slice(100, 105)]).toEqual([0, 1, 2, 3, 0])
    // A host's tag of 259 for a Color is stored as 3, Rgb, and the if for
    // its fields matches no variant: the fields keep what they held.
    memory.set([9, 7, 7, 7, 7], 200)
    call('copy', 200, 259, 1, 2, 3)
    expect([...memory.slice(200, 205)]).toEqual([3, 7, 7, 7, 7])
    // A fill of zeros writes the padding, and any other leaves it.
    memory.fill(0xff, 300, 320)
    call('clear', 300)
    expect([...memory.slice(300, 310)]).toEqual(Array(10).fill(0))
    memory.fill(0xff, 300, 320)
    call('greys', 300, 7)
    expect([...memory.slice(300, 305)]).toEqual([5, 7, 0xff, 0xff, 0xff])
    call('fill', 300, 3, 1, 2, 3)
    expect([...memory.slice(315, 320)]).toEqual([3, 1, 2, 3, 0xff])
    // A load after a store gives the value; a struct that holds one too.
    call('put', 400, 42)
    expect(call('load', 400)).toEqual([5, 42, 0, 0])
    call('put_px', 410, 8)
    expect(call('load_px', 410)).toEqual([5, 8, 0, 0, 9])
    call('call_px', 420)
    expect(call('load_px', 420)).toEqual([3, 1, 2, 3, 4])
    expect(call('size')).toBe(5 + 6 * 10)
  })

  test('data lays out each variant: its tag, its fields, zeros for the padding', () => {
    const source = `${COLOR}${JSON_ENUM}enum Dir { North, East }
data palette: *[3]Color = [Red, Rgb(10, 20, 30), Grey(7)]
data doc: *[2]Json = [String("hi"), Number(1.5)]
data spot = mut [Red]
data xs: []Dir = [North, East]
`
    const text = wat(source)
    expect(text).toContain('"\\00\\00\\00\\00\\00\\03\\0a\\14\\1e\\00\\05\\07")  ;; palette: *[3]Color')
    expect(text).toMatch(/\(data \(i32\.const (\d+)\) "hi"\)\n\s*\(data \(i32\.const \d+\) "\\03\\(..)\\00\\00\\00\\02\\00\\00\\00\\02\\00\\00\\00\\00\\00\\00\\f8\?"\)  ;; doc: \*\[2\]Json/)
    expect(text).toContain('"\\00\\01")  ;; xs: []Dir')
    expect(text).toContain('spot: *mut [1]Color')
    // An f32 given for an f64 field is the f32 widened, as in a register
    expect(wat('enum V { Z, D(f64) }\ndef t = 0.1:f32\ndata d: *[3]V = [D(t), D((t)), D(-t)]\n'))
      .toContain('"\\01\\00\\00\\00\\a0\\99\\99\\b9?\\01\\00\\00\\00\\a0\\99\\99\\b9?\\01\\00\\00\\00\\a0\\99\\99\\b9\\bf")  ;; d: *[3]V')
  })
})

describe('if let and elif let on an enum (5.1 to 5.8)', () => {
  const SOURCE = `${COLOR}${JSON_ENUM}enum Dir { North, East, South, West }
export func red_part(c: Color) -> u8 => if let Red = c { 255 } elif let Rgb(r, _, _) = c { r } elif let Grey(b) = c { b } else { 0 }
func pick() -> Json => Number(2.5)
export func as_number(j: Json) -> f64 => if let Number(x) = j { x } elif let Boolean(b) = j { if b { 1.0 } else { 0.0 } } else { 0.0 }
export func picked() -> f64 => if let Number(x) = pick() { x } else { 0.0 }
export func turn(d: Dir) -> Dir => if let North = d { East } elif let East = d { South } elif let South = d { West } elif let West = d { North }
export func level(p: *Color) -> u8 => if let Grey(b) = p.* { b } else { 0 }
export func grey_of(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(g:) = c { g } else { 0 }
export func is_red_at(p: *Color) -> bool => if let Red = p.* { true } else { false }
export func dir_at(p: *mut u8) -> u32 {
  let d = (p as *mut Dir).*
  if let North = d { return 1 } elif let East = d { return 2 } elif let South = d { return 3 } elif let West = d { return 4 }
}
export func dir_or(p: *mut u8) -> u32 {
  let d = (p as *mut Dir).*
  return if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let West = d { 4 } else { 5 }
}
export func light(c: Color) -> u8 => if let Red = c {
  128
} elif let Blue = c {
  128
} elif let Green = c {
  128
} elif let Rgb(r:, g:, b:) = c {
  max(r, max(g, b))
} elif let Hsl(l:) = c {
  l
} elif let Grey(b) = c {
  b
} elif let Darker(c: inner) = c {
  light(inner.*) / 2
}
export memory 1
`

  test('the branches are nested ifs on the tag; bindings are set from their slots', () => {
    expect(watOf(SOURCE, '(func $red_part')).toBe(lines(
      '(func $red_part (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32) (result i32)',
      '(local $r i32)',
      '(local $b i32)',
      '(if (result i32) (i32.eq (local.get $c_tag) (i32.const 0)) (then (i32.const 255)) (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 3)) (then (local.set $r (local.get $c_0)) (local.get $r)) (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 5)) (then (local.set $b (local.get $c_0)) (local.get $b)) (else (i32.const 0)))))))',
      ')',
    ))
    expect(watOf(SOURCE, '(func $as_number')).toBe(lines(
      '(func $as_number (param $j_tag i32) (param $j_0 i64) (param $j_1 i32) (result f64)',
      '(local $x f64)',
      '(local $b i32)',
      '(if (result f64) (i32.eq (local.get $j_tag) (i32.const 2)) (then (local.set $x (f64.reinterpret_i64 (local.get $j_0))) (local.get $x)) (else (if (result f64) (i32.eq (local.get $j_tag) (i32.const 1)) (then (local.set $b (i32.wrap_i64 (local.get $j_0))) (if (result f64) (local.get $b) (then (f64.const 1)) (else (f64.const 0)))) (else (f64.const 0)))))',
      ')',
    ))
  })

  test('a subject that is no variable is evaluated once, into scratch locals', () => {
    expect(watOf(SOURCE, '(func $picked')).toBe(lines(
      '(func $picked  (result f64)',
      '(local $x f64)',
      '(local $__tmp_0 i32)',
      '(local $__tmp_1 i64)',
      '(local $__tmp_2 i32)',
      '(call $pick)',
      '(local.set $__tmp_2)',
      '(local.set $__tmp_1)',
      '(local.set $__tmp_0)',
      '(if (result f64) (i32.eq (local.get $__tmp_0) (i32.const 2)) (then (local.set $x (f64.reinterpret_i64 (local.get $__tmp_1))) (local.get $x)) (else (f64.const 0)))',
      ')',
    ))
  })

  test('a subject in memory is loaded whole, then taken apart', () => {
    const level = watOf(SOURCE, '(func $level')
    expect(level).toContain('(local.tee $__tmp_0 (i32.load8_u (local.get $p)))')
    expect(level).toMatch(/\(local\.set \$__tmp_4\)\n\(local\.set \$__tmp_3\)\n\(local\.set \$__tmp_2\)\n\(local\.set \$__tmp_1\)\n\(if \(result i32\) \(i32\.eq \(local\.get \$__tmp_1\) \(i32\.const 5\)\) \(then \(local\.set \$b \(local\.get \$__tmp_2\)\) \(local\.get \$b\)\) \(else \(i32\.const 0\)\)\)/)
    expect(watOf(SOURCE, '(func $is_red_at')).toContain('(if (result i32) (i32.eq (local.get $__tmp_1) (i32.const 0)) (then (i32.const 1)) (else (i32.const 0)))')
  })

  test('a chain that names every variant tests every one, the last too, and traps on a tag no variant has', () => {
    expect(watOf(SOURCE, '(func $turn')).toContain('(if (result i32) (i32.eq (local.get $d) (i32.const 3)) (then (i32.const 0)) (else (unreachable)))')
    expect(watOf(SOURCE, '(func $grey_of')).toContain('(if (result i32) (i32.eq (local.get $c_tag) (i32.const 5)) (then (local.set $b (local.get $c_0)) (local.get $b)) (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 3)) (then (local.set $g (local.get $c_1)) (local.get $g)) (else (i32.const 0)))))')
  })

  test('the same modules as the numbers written out', async () => {
    const same = async (a: string, b: string) => expect(Buffer.from(await binary(a)).equals(Buffer.from(await binary(b)))).toBe(true)
    await same(
      `${JSON_ENUM}func classify(j: Json) -> u32 => if let Null = j { 0 } elif let Number(_) = j { 1 } else { 2 }\n`,
      'func classify(tag: u32, a: u64, b: u32) -> u32 => if tag == 0 { 0 } elif tag == 2 { 1 } else { 2 }\n',
    )
  })

  test('a tag no variant has traps in a chain that names every variant, and goes to its else in one that has one', async () => {
    const exports = await instance(SOURCE)
    const memory = new Uint8Array((exports.memory as WebAssembly.Memory).buffer)
    const call = (name: string, ...args: (number | bigint)[]) => (exports[name] as (...a: (number | bigint)[]) => unknown)(...args)
    memory[100] = 2
    expect(call('dir_at', 100)).toBe(3)
    memory[100] = 9
    expect(() => call('dir_at', 100)).toThrow()
    expect(call('dir_or', 100)).toBe(5)
    expect(call('red_part', 9, 0, 0, 0)).toBe(0)
    expect(() => call('light', 9, 0, 0, 0)).toThrow()
  })

  test('what each branch gives, run', async () => {
    const exports = await instance(SOURCE)
    const memory = new Uint8Array((exports.memory as WebAssembly.Memory).buffer)
    const call = (name: string, ...args: (number | bigint)[]) => (exports[name] as (...a: (number | bigint)[]) => unknown)(...args)
    expect([call('red_part', 0, 0, 0, 0), call('red_part', 3, 7, 8, 9), call('red_part', 5, 6, 0, 0), call('red_part', 1, 0, 0, 0)]).toEqual([255, 7, 6, 0])
    expect(call('picked')).toBe(2.5)
    expect(call('as_number', 1, 1n, 0)).toBe(1)
    expect([call('turn', 0), call('turn', 3)]).toEqual([1, 0])
    memory.set([5, 33, 0, 0, 0], 200)
    expect(call('level', 200)).toBe(33)
    memory.set([4, 1, 2, 30, 0], 210)
    expect([call('grey_of', 5, 4, 0, 0), call('grey_of', 3, 1, 2, 3), call('grey_of', 0, 0, 0, 0)]).toEqual([4, 2, 0])
    expect([call('is_red_at', 200), call('light', 4, 1, 2, 30)]).toEqual([0, 30])
    memory.set([3, 10, 40, 20, 0], 220)
    expect(call('light', 6, 220, 0, 0)).toBe(20)
  })

  // A chain of n tests of `subject` against 0 to n - 1, each giving value(k),
  // and an else
  const chain = (subject: string, n: number, value: (k: number) => string, otherwise: string) =>
    `if ${Array.from({ length: n }, (_, k) => `${subject} == ${k} { ${value(k)} }`).join(' elif ')} else { ${otherwise} }`

  // wabt, which the command line assembles with, reads nested code to a depth
  // of only about 150: a chain of more than 64 tests is one block of ifs.
  test('a load, a store or a chain of many tests is flat, and runs', async () => {
    const variants = (n: number) => Array.from({ length: n }, (_, k) => `V${k}(u8)`).join(', ')
    const flat = (source: string, start: string) => watOf(source, start).includes('(block $__tests')
    const at = (n: number) => `enum E { ${variants(n)} }\nexport func ld(p: *E) -> E => p.*\nexport func st(p: *mut E, e: E) { p.* = e }\n`
    expect([flat(at(64), '(func $ld'), flat(at(64), '(func $st')]).toEqual([false, false])
    expect([flat(at(65), '(func $ld'), flat(at(65), '(func $st')]).toEqual([true, true])
    const branches = Array.from({ length: 200 }, (_, k) => `let V${k}(x) = e { x + ${k} }`).join(' elif ')
    const source = `${at(200)}export func code(e: E) -> u32 => if ${branches}\nexport func triple(d: u32) -> u32 => ${chain('d', 200, (k) => `${k * 3}`, '7')}\nexport memory 1\n`
    expect([flat(source, '(func $code'), flat(source, '(func $triple')]).toEqual([true, true])
    const exports = await instance(source)
    const memory = new Uint8Array((exports.memory as WebAssembly.Memory).buffer)
    const call = (name: string, ...args: number[]) => (exports[name] as (...a: number[]) => unknown)(...args)
    memory.set([150, 42], 100)
    expect(call('ld', 100)).toEqual([150, 42])
    memory.set([199, 9], 100)
    expect(call('ld', 100)).toEqual([199, 9])
    memory.fill(0xee, 200, 203)
    call('st', 200, 151, 7)
    expect([...memory.slice(200, 203)]).toEqual([151, 7, 0xee])
    expect([call('code', 0, 5), call('code', 64, 1), call('code', 199, 1)]).toEqual([5, 65, 200])
    expect(() => call('code', 200, 0)).toThrow()
    expect([call('triple', 0), call('triple', 150), call('triple', 199), call('triple', 200)]).toEqual([0, 450, 597, 7])
  })

  test('chains in one another are flat where, nested, they would be too deep together', async () => {
    // A chain in the else of a chain in the else of another: three chains
    // of 56 tests, 168 ifs one inside another if all were nested.
    const units = (subject: string, prefix: string, base: number, rest: string) =>
      `if ${Array.from({ length: 56 }, (_, k) => `let ${prefix}${k} = ${subject} { ${base + k} }`).join(' elif ')} else { ${rest} }`
    const variants = (prefix: string) => Array.from({ length: 60 }, (_, k) => `${prefix}${k}`).join(', ')
    const source = `enum A { ${variants('V')} }\nenum B { ${variants('W')} }\nenum C { ${variants('X')} }\n`
      + `export func pick(a: A, b: B, c: C) -> u32 => ${units('a', 'V', 0, units('b', 'W', 100, units('c', 'X', 200, '999')))}\n`
    const text = watOf(source, '(func $pick')
    // The innermost is nested; each around it would put it more than 100
    // deep, and is flat, the middle one's ifs in the block of the outer one,
    // whose else it is all of
    expect(text.split('(block $__tests').length - 1).toBe(1)
    const exports = await instance(source)
    const pick = exports.pick as (a: number, b: number, c: number) => number
    expect([pick(3, 0, 0), pick(57, 5, 0), pick(57, 58, 55), pick(59, 59, 59)]).toEqual([3, 105, 255, 999])
  })

  // The deepest some WAT nests: ifs, blocks and loops
  const depthOf = (wat: string) => {
    let depth = 0
    let max = 0
    const open: boolean[] = []
    for (let i = 0; i < wat.length; i++) {
      if (wat[i] === '(') {
        const control = /^(?:if|block|loop)\b/.test(wat.slice(i + 1, i + 7))
        open.push(control)
        if (control) max = Math.max(max, ++depth)
      } else if (wat[i] === ')' && open.pop()) depth--
    }
    return max
  }

  test('a long chain stays nested where that nests less: its deep code is in its first branch', async () => {
    // A chain of 65 tests whose first holds a chain of 64: nested, 1 + 64
    // deep; flat, its first branch would be 2 deep (its block and its if)
    const outer = (inner: string) => chain('x', 65, (k) => (k === 0 ? inner : k === 64 ? '7' : `${1000 + k}`), '8')
    const inner = chain('y', 64, (k) => `${k + 1}`, '9999')
    const one = `export func run(x: u32, y: u32) -> u32 => ${outer(inner)}\n`
    const text = watOf(one, '(func $run')
    expect(text.includes('(block $__tests')).toBe(false)
    expect(depthOf(text)).toBe(65)
    // 45 of them, each in the first branch of the one before (the module of
    // #263's base, which assembles there), put the function more than 100
    // deep: it is written with each chain in the form that nests less
    let body = inner
    for (let i = 0; i < 45; i++) body = outer(body)
    const source = `export func run(x: u32, y: u32) -> u32 => ${body}\n`
    expect(depthOf(watOf(source, '(func $run'))).toBeLessThanOrEqual(100)
    const run = (await instance(source)).run as (x: number, y: number) => number
    expect([run(0, 0), run(0, 63), run(0, 64), run(1, 0), run(64, 0), run(65, 0)]).toEqual([1, 64, 9999, 1001, 7, 8])
  }, 30_000)

  test('a chain all of whose else is a flat chain puts its ifs in the same block', async () => {
    // 120 chains of 60 tests, each the else of the one before: nested, 7200
    // ifs deep; each a block of its own, 120 blocks deep. Checking, writing
    // twice and assembling it takes about 3 seconds, and over 30 on a slow
    // macOS runner (#607), so it has a longer limit than the default 5.
    let body = '5000:u32'
    for (let i = 119; i >= 0; i--) {
      body = `if ${Array.from({ length: 60 }, (_, k) => `x == ${k + i} { ${i * 100 + k} }`).join(' elif ')} else { ${body} }`
    }
    const source = `export func run(x: u32) -> u32 => ${body}\n`
    const text = watOf(source, '(func $run')
    expect(text.split('(block $__tests').length - 1).toBe(1)
    expect(depthOf(text)).toBeLessThan(70)
    const run = (await instance(source)).run as (x: number) => number
    expect([run(0), run(59), run(60), run(178), run(179)]).toEqual([0, 59, 159, 11959, 5000])
  }, 60_000)

  test('a function whose code nests too deep is written again with each chain in the form that nests less', async () => {
    // A chain of 64 tests inside 30 loops: nested, 30 * 3 + 64 deep; the
    // chain alone nests 64, no more than a chain may, but in the function it
    // is flat
    let body = `acc += ${chain('x', 64, (k) => `${k * 2}`, '1')}`
    for (let i = 29; i >= 0; i--) body = `for i${i} in 1 {\n${body}\n}`
    const source = `global acc: u32 = 0\nexport func run(x: u32) -> u32 {\nacc = 0\n${body}\nreturn acc\n}\n`
    const text = watOf(source, '(func $run')
    expect(text.split('(block $__tests').length - 1).toBe(1)
    expect(depthOf(text)).toBeLessThanOrEqual(30 * 3 + 2)
    const run = (await instance(source)).run as (x: number) => number
    expect([run(0), run(63), run(64)]).toEqual([0, 126, 1])
  })
  test('code nested deeper than wasm text tools read is one error, at its function', () => {
    // 75 whiles one inside another are 150 blocks and loops: wabt fails on
    // them, or never finishes
    let body = 'acc += 1'
    for (let i = 74; i >= 0; i--) body = `let w${i}: u32 = 0\nwhile w${i} < 1 {\nw${i} += 1\n${body}\n}`
    const source = `export func run() -> u32 {\nlet acc: u32 = 0\n${body}\nreturn acc\n}\n`
    expect(() => wat(source)).toThrow("function 'run' nests its code 7620 deep in wasm, more than the 7000 that wasm text tools read")
    try {
      wat(source)
    } catch (e) {
      expect((e as NestingLimitError).offset).toBe(source.indexOf('func run'))
    }
    // 60 of them, 120 deep, are read
    let shallow = 'acc += 1'
    for (let i = 59; i >= 0; i--) shallow = `let w${i}: u32 = 0\nwhile w${i} < 1 {\nw${i} += 1\n${shallow}\n}`
    expect(() => wat(`export func run() -> u32 {\nlet acc: u32 = 0\n${shallow}\nreturn acc\n}\n`)).not.toThrow()
  })

  test('an if that is the condition of another counts less than one in a branch', async () => {
    // `a || b || c ...` is ifs each in the condition of the next, which wabt
    // reads 255 deep: 200 tests are within the limit, as main assembles them,
    // and so are 248
    const tests = (n: number) => Array.from({ length: n }, (_, k) => `x == ${k * 3}`).join(' || ')
    const source = `export func run(x: u32) -> bool => ${tests(200)}\n`
    expect(nestingOf(watOf(source, '(func $run'))).toBeLessThanOrEqual(MAX_NESTING)
    const run = (await instance(source)).run as (x: number) => number
    expect([run(0), run(597), run(598), run(600)]).toEqual([1, 1, 0, 0])
    expect(nestingOf(watOf(`export func run(x: u32) -> bool => ${tests(248)}\n`, '(func $run'))).toBe(6994)
    expect(() => wat(`export func run(x: u32) -> bool => ${tests(249)}\n`)).toThrow("function 'run' nests its code 7022 deep")
    // As the condition of an if, the chain is in one more if: 247 tests are
    // within the limit; as that of a while, in a block and a loop too: 242
    // (2.12)
    const inIf = (n: number) => `export func run(x: u32) -> bool {\nif ${tests(n)} { return true }\nreturn false\n}\n`
    const inWhile = (n: number) => `export func run(x: u32) -> bool {\nwhile ${tests(n)} { return true }\nreturn false\n}\n`
    expect(() => wat(inIf(247))).not.toThrow()
    expect(() => wat(inIf(248))).toThrow("function 'run' nests its code 7022 deep")
    expect(() => wat(inWhile(242))).not.toThrow()
    expect(() => wat(inWhile(243))).toThrow("function 'run' nests its code 7014 deep")
    // A block or a loop that is the condition of an if counts 30, as an
    // operand does
    expect(nestingOf('(if (block (result i32) (i32.const 1)) (then))')).toBe(106)
    expect(nestingOf('(if (i32.const 1) (then (drop (block (result i32) (i32.const 1)))))')).toBe(156)
  })

  test('a float constant counts what wabt reads it with', () => {
    // wabt reads a decimal float with strtod, whose stack frame is 8 KiB: 210
    // additions of 1.5 are past the limit (wabt hangs on them), of 1 not
    const sum = (term: string) => `export func run(x: f64) -> f64 => x${` + ${term}`.repeat(210)}\n`
    expect(() => wat(sum('1.5'))).toThrow("function 'run' nests its code 7500 deep")
    expect(() => wat(sum('x'))).not.toThrow()
    // nan, inf and hex floats are read by wabt itself
    expect(nestingOf('(f64.add (f64.const 1.5) (f64.const -0))')).toBe(1230)
    expect(nestingOf('(f64.add (f64.const inf) (f64.const nan))')).toBe(60)
    expect(nestingOf('(f32.add (f32.const 0x1p+0) (f32.const -nan))')).toBe(60)
  })

  test('a function past the limit only because a chain is nested is written with it flat', async () => {
    // A 60-test chain whose else is a 147-term sum: with the chain nested the
    // sum is 60 ifs deep, past the limit; flat, it is 2
    const sum = Array.from({ length: 147 }, () => 'y').join(' + ')
    const source = `export func run(x: u32, y: u32) -> u32 => ${chain('x', 60, (k) => `${k * 7 + 1}`, sum)}\n`
    const text = watOf(source, '(func $run')
    expect(text.split('(block $__tests').length - 1).toBe(1)
    expect(nestingOf(text)).toBeLessThanOrEqual(MAX_NESTING)
    const run = (await instance(source)).run as (x: number, y: number) => number
    expect([run(0, 3), run(59, 3), run(60, 3), run(69, 1)]).toEqual([1, 414, 441, 147])
  })
})

describe('the editor (6.7)', () => {
  const SOURCE = `enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8) }
func light(c: Color) -> u8 => if let Red = c { 128 } elif let Rgb(r, _, _) = c { r } elif let Hsl(l:) = c { l }
func f() -> u8 => light(Hsl(l: 3, h: 1, s: 2))
func g() -> Color => Red
`
  const parsed = parse(SOURCE)
  const result = typecheck(parsed.module!, { source: SOURCE })
  // The offset of the n_th `word` (from 0) as a whole name
  const at = (word: string, n = 0) => {
    const re = new RegExp(`(?<![A-Za-z0-9_-])${word}(?![A-Za-z0-9_-])`, 'g')
    let m: RegExpExecArray | null = null
    for (let i = 0; i <= n; i++) m = re.exec(SOURCE)
    if (!m) throw new Error(`no ${word} ${n}`)
    return m.index
  }
  const shown = (offset: number) => {
    const r = hover(SOURCE, parsed.module!, result, offset)
    return r ? hoverText(r) : null
  }

  test('hover', () => {
    expect(shown(at('Color'))).toBe('type Color: enum { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8) }')
    expect(shown(at('Color', 1))).toBe('type Color: enum { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8) }')
    expect(shown(at('Red'))).toBe('variant Red: Color = 0')
    expect(shown(at('Red', 1))).toBe('variant Red: Color = 0')
    expect(shown(at('Rgb'))).toBe('variant Rgb: (r: u8, g: u8, b: u8) -> Color = 1')
    expect(shown(at('Hsl', 2))).toBe('variant Hsl: (h: u8, s: u8, l: u8) -> Color = 2')
    expect(shown(at('r', 1))).toBe('local r: u8')
    expect(shown(at('l'))).toBe('field l: u8')
    expect(shown(at('l', 3))).toBe('field l: u8')
  })

  test('definition and references', () => {
    const def = (offset: number) => gotoDefinition(SOURCE, parsed.module!, result, offset)?.location.offset
    expect(def(at('Red', 2))).toBe(at('Red'))
    expect(def(at('Hsl', 2))).toBe(at('Hsl'))
    expect(def(at('Color', 1))).toBe(at('Color'))
    expect(def(at('r', 2))).toBe(at('r', 1))
    expect(def(at('l', 3))).toBe(at('l'))
    const refs = (offset: number) => findReferences(SOURCE, parsed.module!, result, offset)?.references.map((r) => r.offset)
    expect(refs(at('Red'))).toEqual([at('Red', 1), at('Red', 2)])
    expect(refs(at('l'))).toEqual([at('l', 1), at('l', 3)])
  })

  test('an enum left out declares nothing: no answer at its variants or payload fields', () => {
    const source = 'enum Q { A(m: u8) }\nenum Q { B, C(n: u16) }\nenum R { B }\nfunc f() -> R => B\n'
    const p = parse(source)
    const checked = typecheck(p.module!, { source })
    for (const offset of [source.indexOf('n: u16'), source.indexOf('B, C'), source.indexOf('C(n')]) {
      expect([hover(source, p.module!, checked, offset), gotoDefinition(source, p.module!, checked, offset), findReferences(source, p.module!, checked, offset), rename(source, p.module!, checked, offset)]).toEqual([null, null, null, null])
    }
  })

  test("a payload field named before its value is the field, whatever is spelled like it; a shorthand reads the variable", () => {
    const source = 'enum Color { Red, Grey(b: u8), Rgb(r: u8, g: u8) }\ndef b = 7\ndef r = 5\nfunc f(c: Color) -> u8 => if let Grey(b: v) = c { v + b } else { 0 }\nfunc g() -> Color => Rgb(r:, g: 1)\n'
    const p = parse(source)
    const checked = typecheck(p.module!, { source })
    const label = source.indexOf('b: v')
    expect(gotoDefinition(source, p.module!, checked, label)?.location.offset).toBe(source.indexOf('b: u8'))
    expect(rename(source, p.module!, checked, label)?.locations.map((l) => l.offset)).toEqual([source.indexOf('b: u8'), label])
    const shorthand = source.indexOf('r:,')
    expect(hoverText(hover(source, p.module!, checked, shorthand)!)).toBe('def r: int(5) = 5')
    expect(gotoDefinition(source, p.module!, checked, shorthand)?.location.offset).toBe(source.indexOf('def r'))
  })

  test('rename finds an enum, a variant and a payload field everywhere the module names it', () => {
    const places = (offset: number) => rename(SOURCE, parsed.module!, result, offset)?.locations.map((l) => l.offset)
    expect(places(at('Color'))).toEqual([at('Color'), at('Color', 1), at('Color', 2)])
    expect(places(at('Hsl'))).toEqual([at('Hsl'), at('Hsl', 1), at('Hsl', 2)])
    expect(places(at('l'))).toEqual([at('l'), at('l', 1), at('l', 3)])
  })

  test('the outline and the metadata list the enum and its variants', () => {
    expect(documentSymbols(SOURCE, parsed.module!, result).map((s) => `${s.kind} ${s.name}`).slice(0, 4)).toEqual(['type Color', 'variant Red', 'variant Rgb', 'variant Hsl'])
    const meta = buildMeta(parsed.module!, SOURCE, { checkResult: result })
    const variant = meta.symbols.find((s) => s.name === 'Rgb')
    expect(variant?.kind).toBe('variant')
    expect(variant?.value).toBe('1')
    expect(meta.types[variant?.type ?? -1]?.type).toBe('(r: u8, g: u8, b: u8) -> Color')
    expect(meta.symbols.find((s) => s.name === 'r' && s.kind === 'local')).toBeDefined()
  })

  test('a name of a refused pattern is shown with no type, where it is bound and where it is used', () => {
    const source = `enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 => if let Rgb(r, b:) = c { r } else { 0 }
`
    const p = parse(source)
    const checked = typecheck(p.module!, { source })
    expect(checked.errors.map((e) => e.message)).toEqual(['a variant pattern takes its parts all by position or all by name'])
    const bound = source.indexOf('r, b:')
    const used = source.indexOf('{ r }') + 2
    const shown = { name: 'r', type: '', kind: 'local' }
    expect([hover(source, p.module!, checked, bound), hover(source, p.module!, checked, used)]).toEqual([shown, shown])
    expect(hoverText(shown)).toBe('local r')
    // Its uses are its own, a symbol with no type to show
    const meta = buildMeta(p.module!, source, { checkResult: checked })
    const key = (offset: number) => `${source.slice(0, offset).split('\n').length - 1}:${offset - source.lastIndexOf('\n', offset - 1) - 1}`
    const symbols = [meta.hints[key(bound)], meta.hints[key(used)]].map((h) => (h?.symbol !== undefined ? meta.symbols[h.symbol] : undefined))
    expect(symbols.map((s) => s && { name: s.name, refused: s.refused, def: s.def, refs: s.refs })).toEqual([
      { name: 'r', refused: true, def: key(bound), refs: [key(used)] },
      { name: 'r', refused: true, def: key(bound), refs: [key(used)] },
    ])
  })

  test('a variable given a refused value is shown with no type', () => {
    const source = 'type P = (x: u32)\nfunc f(b: bool, s: P, z: Nope) -> u32 {\n  let x = -b\n  let y = s & 1\n  let w = z\n  return 0\n}\n'
    const p = parse(source)
    const checked = typecheck(p.module!, { source })
    for (const [name, at] of [['x', 'x ='], ['y', 'y ='], ['w', 'w ='], ['z', 'z: Nope'], ['z', 'z\n']]) {
      expect(hover(source, p.module!, checked, source.indexOf(at))).toEqual({ name, type: '', kind: 'local' })
    }
  })
})

describe('a payload written in parentheses keeps its conversion', () => {
  // The conversion of `x` is recorded on `(x)`, the node written: storing
  // `B((x))` must widen it as `B(x)` does.
  const SOURCE = `enum E { A, B(y: u64) }
enum F { N, V(z: f64) }
data a: *mut [2]E = mut [A, A]
data b: *mut [2]F = mut [N, N]
export func one(x: u8) { a[0] = B((x)) }
export func all(x: u8) { a[..] = B(((x))) }
export func float(x: f32) { b[1] = V((x)) }
export func y(i: u32#2) -> u64 => if let B(y) = a[i] { y } else { 0 }
export func z() -> f64 => if let V(z) = b[1] { z } else { 0.0 }`

  test('one element, a fill and a float payload are valid and widen', async () => {
    const e = await instance(SOURCE)
    const run = (name: string, ...args: unknown[]) => (e[name] as (...a: unknown[]) => unknown)(...args)
    run('one', 200)
    expect(run('y', 0)).toBe(200n)
    run('all', 7)
    expect(run('y', 0)).toBe(7n)
    expect(run('y', 1)).toBe(7n)
    run('float', 1.5)
    expect(run('z')).toBe(1.5)
  })
})
