import { describe, test, expect } from 'bun:test'
import { join } from 'node:path'
import { Glob } from 'bun'
import { parse } from './parser'
import { lookChecks, typecheck, typecheckProgram } from './checker'
import { loadModule } from './loader'
import { buildMeta } from './meta'
import {
  gotoDefinition,
  hover,
  hoverText,
  type HoverResult,
  findReferences,
  documentSymbols,
  signatureHelp,
  workspaceSymbols,
  rename,
} from './queries'
import { resolve } from 'path'

function setup(code: string) {
  const result = parse(code)
  expect(result.errors).toEqual([])
  const check = typecheck(result.module!)
  return { source: code, module: result.module!, check }
}

const offsetsOf = (locations: { offset: number }[]) => locations.map((l) => l.offset).sort((a, b) => a - b)

// Where a field is declared, and the places that name it
function fieldPlaces(...at: Parameters<typeof findReferences>): number[] {
  const found = findReferences(...at)
  return offsetsOf([...(found?.definition ? [found.definition] : []), ...(found?.references ?? [])])
}

describe('gotoDefinition', () => {
  test('finds function definition', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)`
    const { source, module, check } = setup(code)

    // Find 'add' in the call site (second occurrence)
    const callOffset = code.lastIndexOf('add')
    const result = gotoDefinition(source, module, check, callOffset)
    expect(result).not.toBeNull()
    expect(result!.name).toBe('add')
    // Definition offset is the span start (start of 'func' keyword)
    expect(result!.location.offset).toBe(0)
  })

  test('finds global definition', () => {
    const code = `global counter: i32 = 0\nfunc inc() { counter += 1 }`
    const { source, module, check } = setup(code)

    const useOffset = code.lastIndexOf('counter')
    const result = gotoDefinition(source, module, check, useOffset)
    expect(result).not.toBeNull()
    expect(result!.name).toBe('counter')
  })

  test('returns null for non-identifier position', () => {
    const code = `func test() -> i32 => 42`
    const { source, module, check } = setup(code)

    // Offset at '(' which is not an identifier
    const parenOffset = code.indexOf('(')
    const result = gotoDefinition(source, module, check, parenOffset)
    expect(result).toBeNull()
  })
})

describe('hover', () => {
  test('shows function type', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('add')
    const result = hover(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.kind).toBe('func')
    expect(result!.type).toContain('i32')
  })

  test('shows def value', () => {
    const code = `def magic = 42:u32`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('magic')
    const result = hover(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.kind).toBe('def')
    expect(result!.value).toBe('42')
  })

  test('shows global type', () => {
    const code = `global x: u64 = 0`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('x')
    const result = hover(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.kind).toBe('global')
    expect(result!.type).toBe('u64')
  })

  test('shows param type inside function', () => {
    const code = `func test(input: []u8, count: u32) -> u64 { return 0 }`
    const { source, module, check } = setup(code)

    const dataOffset = code.indexOf('input')
    const result = hover(source, module, check, dataOffset)
    expect(result).not.toBeNull()
    expect(result!.name).toBe('input')
    expect(result!.type).toContain('[]u8')
  })

  test('shows local type inside function', () => {
    const code = `func test() { let sum: u64 = 0 }`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('sum')
    const result = hover(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.name).toBe('sum')
    expect(result!.type).toBe('u64')
  })

  test('shows type for reference to local', () => {
    const code = `func test() -> u64 { let x: u64 = 42\n return x }`
    const { source, module, check } = setup(code)

    const useOffset = code.lastIndexOf('x')
    const result = hover(source, module, check, useOffset)
    expect(result).not.toBeNull()
    expect(result!.type).toBe('u64')
  })
})

describe('generic types and comptime function parameters', () => {
  const code = `func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func last(comptime T: type, v: *Vec(T)) -> T => v.ptr[v.len - 1]
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  if before(xs.ptr[1], xs.ptr[0]) { xs.ptr[0] = xs.ptr[1] }
}
func ascending(a: i32, b: i32) -> bool => a < b
export func f(v: *Vec(u32), xs: []mut i32) -> u32 {
  sort(xs, ascending)
  return last(v)
}`
  const declared = 'generic type(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)'

  test('hover on a generic type shows its declaration and its applications, where it is declared and where it is applied', () => {
    const { source, module, check } = setup(code)
    const shown = { name: 'Vec', type: declared, kind: 'typefunc', instances: [{ in: ['Vec(u32)'], type: '(ptr: [*]mut u32, len: u32, cap: u32) (3 slots)' }] }
    expect(hover(source, module, check, code.indexOf('Vec'))).toEqual(shown)
    expect(hover(source, module, check, code.indexOf('Vec(T)'))).toEqual(shown)
    expect(hover(source, module, check, code.indexOf('Vec(u32)') + 1)).toEqual(shown)
  })

  test('a generic type is listed as a type, and is found from where it is applied', () => {
    const { source, module, check } = setup(code)
    expect(documentSymbols(source, module, check).map(s => [s.name, s.kind, s.type])).toEqual([
      ['Vec', 'type', declared],
      ['last', 'func', 'generic func(comptime T: type, v: *Vec(T)) -> T'],
      ['sort', 'func', 'generic func(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool)'],
      ['ascending', 'func', 'func(a: i32, b: i32) -> bool'],
      ['f', 'func', 'func(v: *Vec(u32), xs: []mut i32) -> u32'],
    ])
    expect(gotoDefinition(source, module, check, code.indexOf('Vec(u32)'))?.location.offset).toBe(0)
    const references = findReferences(source, module, check, code.indexOf('Vec'))
    expect(references?.references.map(r => r.offset).sort((a, b) => a - b)).toEqual([code.indexOf('Vec(T)'), code.indexOf('Vec(u32)')])
  })

  test('a call that gives a function for a comptime parameter shows the instance it uses', () => {
    const { source, module, check } = setup(code)
    expect(hover(source, module, check, code.indexOf('sort(xs, ascending)'))).toEqual({
      name: 'sort', type: 'func(xs: []mut i32)', kind: 'generic', calls: 'sort(T = i32, before = ascending)',
    })
    // The function given is a use of that function.
    expect(hover(source, module, check, code.indexOf('ascending)'))).toEqual({ name: 'ascending', type: 'func(a: i32, b: i32) -> bool', kind: 'func' })
    expect(findReferences(source, module, check, code.indexOf('ascending'))?.references.map(r => r.offset)).toEqual([code.indexOf('ascending)')])
  })

  test('a comptime function parameter is defined at its name and found at each use', () => {
    // The name stands after the keyword, whatever lies between: it is where
    // the parser read it, with no source text to search for it.
    const program = `func twice(comptime T: type, comptime /* f, the step */ f: (T) -> T, x: T) -> T => f(f(x))
func thrice(comptime T: type, comptime f: (T) -> T, x: T) -> T => twice(T, f, f(x))
func inc(x: u32) -> u32 => x + 1
export func up(x: u32) -> u32 => thrice(inc, x)
`
    const { source, module, check } = setup(program)
    const declared = program.indexOf('f: (T)')
    const uses = [program.indexOf('=> f(f(x))') + 3, program.indexOf('=> f(f(x))') + 5]
    for (const at of [declared, ...uses]) {
      expect(gotoDefinition(source, module, check, at)).toEqual({ name: 'f', location: { offset: declared, length: 1 } })
      expect(rename(source, module, check, at)).toEqual({
        oldName: 'f',
        locations: [declared, ...uses].map(offset => ({ offset, length: 1 })),
      })
    }
    // Passed on for another's comptime function parameter, it is used there too.
    const second = program.indexOf('f: (T)', program.indexOf('func thrice'))
    expect(rename(source, module, check, second)?.locations.map(l => l.offset)).toEqual([
      second, program.indexOf('twice(T, f') + 9, program.indexOf('f(x))', second),
    ])
    // It is the generic's own name, declared with a function type, and in each
    // instance the function that instance was given: where it is declared,
    // where it is called and where it is passed on.
    const shown = { name: 'f', type: '(T) -> T', kind: 'comptime parameter', instances: [{ in: ['twice(T = u32, f = inc)'], type: 'inc(x: u32) -> u32' }] }
    for (const at of [declared, ...uses]) expect(hover(source, module, check, at)).toEqual(shown)
    expect(hover(source, module, check, program.indexOf('twice(T, f') + 9)).toEqual({ ...shown, instances: [{ in: ['thrice(T = u32, f = inc)'], type: 'inc(x: u32) -> u32' }] })
    // A function is renamed where its name is written, after `func`.
    expect(rename(source, module, check, program.indexOf('inc'))?.locations.map(l => l.offset)).toEqual([
      program.indexOf('func inc') + 5, program.indexOf('thrice(inc') + 7,
    ])
  })

  // No applied type has the type parameter: it is found from the generic
  // type as written, applied or not, as a generic function's is.
  const shapes = `global len: u32 = 7
func Box(comptime T: type) -> type => (v: T, len: u32)
func Two(comptime T: type, comptime U: type) -> type => (a: Box(T), b: ?*Two(U, T), f: (T, U) -> T)
func open(comptime T: type, b: Box(T)) -> T => b.v
`
  const applied = 'export func f(b: Box(u8), t: *Two(u8, i64)) -> u32 => open(b) + b.len + len\n'
  for (const [what, program] of [['never applied', shapes], ['applied', shapes + applied]]) {
    test(`a generic type's type parameter is defined in its declaration and found at each use (${what})`, () => {
      const { source, module, check } = setup(program)
      const declared = program.indexOf('T: type')
      const use = program.indexOf('v: T') + 3
      for (const at of [declared, use]) {
        expect(gotoDefinition(source, module, check, at)).toEqual({ name: 'T', location: { offset: declared, length: 1 } })
        expect(findReferences(source, module, check, at)).toEqual({
          definition: { offset: declared, length: 1 },
          references: [{ offset: use, length: 1 }],
        })
        expect(rename(source, module, check, at)).toEqual({
          oldName: 'T',
          locations: [declared, use].map(offset => ({ offset, length: 1 })),
        })
      }
      // Each of two type parameters has its own uses: as a type argument of
      // another generic type and of its own, and in a function type.
      const two = program.indexOf('func Two')
      const t = program.indexOf('T: type', two)
      expect(rename(source, module, check, program.indexOf('Box(T)', two) + 4)?.locations.map(l => l.offset)).toEqual([
        t, program.indexOf('Box(T)', two) + 4, program.indexOf('Two(U, T)') + 7, program.indexOf('(T, U)') + 1, program.indexOf('-> T', two) + 3,
      ])
      const u = program.indexOf('U: type')
      expect(rename(source, module, check, u)?.locations.map(l => l.offset)).toEqual([
        u, program.indexOf('Two(U, T)') + 4, program.indexOf('(T, U)') + 4,
      ])
      // The T of the generic function after them is that function's.
      const ofOpen = program.indexOf('T: type', program.indexOf('func open'))
      expect(gotoDefinition(source, module, check, program.indexOf('-> T => b.v') + 3)?.location.offset).toBe(ofOpen)
      expect(rename(source, module, check, ofOpen)?.locations.length).toBe(3)
    })
  }

  test('a generic type\'s own names are not the module\'s names spelled the same', () => {
    // By name, the field len was shown as the global len and the field b as
    // the parameter b of f, and a rename from either edited that one. A
    // generic's own names are never looked up by name: a field is shown as
    // it is declared and as it is in each application, and is not followed.
    const program = shapes + applied
    const { source, module, check } = setup(program)
    // Two refers to itself through a pointer, which a type may (2.8, Types
    // That Refer to Themselves): Two(u8, i64) has a b of ?*Two(i64, u8),
    // whose a is a Box(i64).
    expect(hover(source, module, check, program.indexOf('len: u32)'))).toEqual({
      name: 'len', type: 'u32', kind: 'field', instances: [{ in: ['Box(u8)', 'Box(i64)'], type: 'u32' }],
    })
    expect(hover(source, module, check, program.indexOf('b: ?*Two'))).toEqual({
      name: 'b', type: '?*Two(U, T)', kind: 'field',
      instances: [{ in: ['Two(i64, u8)'], type: '?*Two(u8, i64)' }, { in: ['Two(u8, i64)'], type: '?*Two(i64, u8)' }],
    })
    for (const field of [program.indexOf('len: u32)'), program.indexOf('b: ?*Two')]) {
      expect(gotoDefinition(source, module, check, field)?.location.offset).toBe(rename(source, module, check, field)!.declared![0].offset)
      // Its references are the field's own places, those rename has
      expect(fieldPlaces(source, module, check, field)).toEqual(offsetsOf(rename(source, module, check, field)!.locations))
    }
    // Renamed, a field is renamed where its generic type declares it and where
    // an application's is named: the global len and the parameters b stay.
    const places = (offset: number) => rename(source, module, check, offset)?.locations.map((l) => l.offset)
    expect(places(program.indexOf('len: u32)'))).toEqual([program.indexOf('len: u32)'), program.indexOf('b.len') + 2])
    expect(places(program.indexOf('b.len') + 2)).toEqual([program.indexOf('len: u32)'), program.indexOf('b.len') + 2])
    expect(places(program.indexOf('b: ?*Two'))).toEqual([program.indexOf('b: ?*Two')])
    // The type parameter is what each application gives it.
    const t = { name: 'T', type: 'type', kind: 'type parameter', instances: [{ in: ['Box(u8)'], type: 'u8' }, { in: ['Box(i64)'], type: 'i64' }] }
    expect(hover(source, module, check, program.indexOf('T: type'))).toEqual(t)
    expect(hover(source, module, check, program.indexOf('v: T') + 3)).toEqual(t)
    // The global is still itself, and so are the generic types: where one is
    // declared and where another names it.
    expect(hover(source, module, check, program.indexOf('len: u32 = 7'))).toEqual({ name: 'len', type: 'u32', kind: 'global' })
    expect(rename(source, module, check, program.indexOf('+ len') + 2)?.locations.map(l => l.offset)).toEqual([
      program.indexOf('len: u32 = 7'), program.indexOf('+ len') + 2,
    ])
    expect(hover(source, module, check, program.indexOf('Box(comptime'))?.kind).toBe('typefunc')
    expect(hover(source, module, check, program.indexOf('a: Box(T)') + 3)?.kind).toBe('typefunc')
  })

  test('a type parameter of a generic type is not a type of the module with its name', () => {
    // The checker reports the clash; the editor still must not answer for the wrong T.
    const clash = 'type T = u64\nfunc Box(comptime T: type) -> type => (v: T)\n'
    const { source, module, check } = setup(clash)
    const declared = clash.indexOf('T: type')
    const use = clash.indexOf('v: T') + 3
    // Box is never applied: there is nothing T is bound to.
    expect(hover(source, module, check, declared)).toEqual({ name: 'T', type: 'type', kind: 'type parameter' })
    expect(hover(source, module, check, use)).toEqual({ name: 'T', type: 'type', kind: 'type parameter' })
    expect(gotoDefinition(source, module, check, use)?.location.offset).toBe(declared)
    expect(rename(source, module, check, use)?.locations.map(l => l.offset)).toEqual([declared, use])
    expect(hover(source, module, check, clash.indexOf('T = u64'))).toEqual({ name: 'T', type: 'u64', kind: 'type' })
    expect(rename(source, module, check, clash.indexOf('T = u64'))?.locations.map(l => l.offset)).toEqual([clash.indexOf('T = u64')])
  })
})

describe('generic functions', () => {
  const code = `func find(comptime T: type, xs: []T, x: T) -> u32 {
  for i, v in xs {
    return i when v == x
  }
  return xs.len
}
func contains(comptime T: type, xs: []T, x: T) -> bool => find(xs, x) < xs.len
export func has_byte(xs: []u8, x: u8) -> bool => contains(xs, x)
export func index_of(xs: []u32, x: u32) -> u32 => find(u32, xs, x)`

  test('hover on the name of a generic shows the signature it was written with, and its instances', () => {
    const { source, module, check } = setup(code)
    const result = hover(source, module, check, code.indexOf('find'))
    // In the order they were first asked for: index_of asks for u32 while
    // the module is checked, contains(T = u8) for u8 once its body is.
    expect(result).toEqual({
      name: 'find',
      type: 'generic func(comptime T: type, xs: []T, x: T) -> u32',
      kind: 'generic',
      instances: [
        { in: ['find(T = u32)'], type: 'func(xs: []u32, x: u32) -> u32' },
        { in: ['find(T = u8)'], type: 'func(xs: []u8, x: u8) -> u32' },
      ],
    })
  })

  test('hover on a call shows the signature of the instance that call uses, and which instance it is', () => {
    const { source, module, check } = setup(code)
    const inferred = hover(source, module, check, code.indexOf('contains(xs, x)'))
    expect(inferred).toEqual({ name: 'contains', type: 'func(xs: []u8, x: u8) -> bool', kind: 'generic', calls: 'contains(T = u8)' })
    // Anywhere on the name, also when the type argument is written.
    const explicit = hover(source, module, check, code.indexOf('find(u32') + 2)
    expect(explicit).toEqual({ name: 'find', type: 'func(xs: []u32, x: u32) -> u32', kind: 'generic', calls: 'find(T = u32)' })
    // In a generic's body, the one instance of contains calls one instance of find.
    expect(hover(source, module, check, code.indexOf('find(xs, x) <'))).toEqual({
      name: 'find', type: 'func(xs: []u8, x: u8) -> u32', kind: 'generic', calls: 'find(T = u8)',
    })
  })

  test('a generic is listed once, and its instances are not', () => {
    const { source, module, check } = setup(code)
    const symbols = documentSymbols(source, module, check)
    expect(symbols.map(s => [s.name, s.type])).toEqual([
      ['find', 'generic func(comptime T: type, xs: []T, x: T) -> u32'],
      ['contains', 'generic func(comptime T: type, xs: []T, x: T) -> bool'],
      ['has_byte', 'func(xs: []u8, x: u8) -> bool'],
      ['index_of', 'func(xs: []u32, x: u32) -> u32'],
    ])
  })

  test('references to a generic include the calls in generic bodies, at their place in the source', () => {
    const { source, module, check } = setup(code)
    const result = findReferences(source, module, check, code.indexOf('find'))
    expect(result!.references.map(r => r.offset).sort((a, b) => a - b)).toEqual([
      code.indexOf('find(xs, x) <'),
      code.indexOf('find(u32'),
    ])
  })

  test('the signature offered at a call is that of the instance the call uses', () => {
    const { source, module, check } = setup(code)
    expect(signatureHelp(source, module, check, code.indexOf('find(u32') + 1)).toEqual({
      name: 'find',
      params: [{ name: 'xs', type: '[]u32' }, { name: 'x', type: 'u32' }],
      returnType: 'u32',
    })
    // At its declaration a generic has no one signature to offer.
    expect(signatureHelp(source, module, check, code.indexOf('find'))).toBeNull()
  })

  // Two functions with a parameter of one name, the generic one second and
  // first: by name alone, a use in the generic's body would be the other
  // function's parameter, and a rename from it would edit that function.
  const helper = 'func helper(x: []u8) -> u32 => x.len\n'
  const id = 'func id(comptime T: type, x: T) -> T => x\n'
  const user = 'export func f(a: f64, s: []u8) -> f64 => id(a) + (helper(s) to f64)\n'
  for (const shared of [helper + id + user, id + helper + user]) {
    test(`a name in a generic's body is the generic's own (${shared.startsWith(id) ? 'generic first' : 'generic last'})`, () => {
      const { source, module, check } = setup(shared)
      const param = shared.indexOf('x: T')
      const use = shared.indexOf('=> x\n') + 3
      for (const at of [param, use]) {
        expect(gotoDefinition(source, module, check, at)?.location.offset).toBe(param)
        expect(findReferences(source, module, check, at)).toEqual({
          definition: { offset: param, length: 1 },
          references: [{ offset: use, length: 1 }],
        })
        expect(rename(source, module, check, at)?.locations.map(l => l.offset)).toEqual([param, use])
      }
      // The other function's parameter is still its own.
      const other = shared.indexOf('x: []u8')
      expect(rename(source, module, check, shared.indexOf('x.len'))?.locations.map(l => l.offset)).toEqual([other, shared.indexOf('x.len')])
    })
  }

  for (const [what, program] of [['never instantiated', `global x: u32 = 0\n${id}`], ['instantiated', `global x: u32 = 0\n${id}${user}`]]) {
    test(`hover on a generic's own name is not that of a module name spelled the same (${what})`, () => {
      // By name, the parameter x was shown as the global x. What a generic's
      // own name is depends on the instance: it is shown with the type it is
      // declared with and its type in each instance. With none, the body is
      // checked all the same (#282), and a use is the parameter.
      const { source, module, check } = setup(program)
      const declared = { name: 'x', type: 'T', kind: 'local' }
      const instances = [{ in: ['id(T = f64)'], type: 'f64' }]
      const own = what === 'instantiated' ? { ...declared, instances } : declared
      expect(hover(source, module, check, program.indexOf('x: T'))).toEqual(own)
      expect(hover(source, module, check, program.indexOf('=> x\n') + 3)).toEqual(own)
      const t = what === 'instantiated' ? { name: 'T', type: 'type', kind: 'type parameter', instances } : { name: 'T', type: 'type', kind: 'type parameter' }
      expect(hover(source, module, check, program.indexOf('T: type'))).toEqual(t)
      expect(hover(source, module, check, program.indexOf('-> T') + 3)).toEqual(t)
      // The global is still itself, and the generic its own name.
      expect(hover(source, module, check, program.indexOf('x: u32'))).toEqual({ name: 'x', type: 'u32', kind: 'global' })
      expect(hover(source, module, check, program.indexOf('id('))?.kind).toBe('generic')
    })
  }

  test('with no instance to go by, a name in a generic\'s body is the one its check finds', () => {
    const { source, module, check } = setup(helper + id)
    const param = (helper + id).indexOf('x: T')
    const use = (helper + id).indexOf('=> x\n') + 3
    for (const at of [param, use]) {
      expect(gotoDefinition(source, module, check, at)?.location.offset).toBe(param)
      expect(rename(source, module, check, at)?.locations.map(l => l.offset)).toEqual([param, use])
    }
    // What the body names in the module is still found.
    const calls = 'func twice(a: u32) -> u32 => a * 2\nfunc g(comptime T: type, n: u32) -> u32 => twice(n)\n'
    const unused = setup(calls)
    expect(gotoDefinition(unused.source, unused.module, unused.check, calls.indexOf('twice(n)'))?.location.offset).toBe(0)
  })

  // No instance has the type parameter: it is found from the generic as
  // written, used or not.
  const typed = `type Pt = (q: i32, r: i32)
func keep(comptime T: type, x: T) -> T {
  let y: T = x
  return y
}
func both(comptime A: type, comptime B: type, a: A, b: B) -> (A, B) => (keep(A, a), B(b))
`
  const calls = 'export func f(n: u8) -> u8 => keep(n) + both(n, 2:u64).0\n'
  for (const [what, program] of [['never instantiated', typed], ['instantiated', typed + calls]]) {
    test(`a type parameter is defined in its generic and found at each use (${what})`, () => {
      const { source, module, check } = setup(program)
      const declared = program.indexOf('T: type')
      const uses = [program.indexOf('x: T') + 3, program.indexOf('-> T') + 3, program.indexOf('y: T') + 3]
      for (const at of [declared, ...uses]) {
        expect(gotoDefinition(source, module, check, at)).toEqual({ name: 'T', location: { offset: declared, length: 1 } })
        expect(findReferences(source, module, check, at)).toEqual({
          definition: { offset: declared, length: 1 },
          references: uses.map(offset => ({ offset, length: 1 })),
        })
        expect(rename(source, module, check, at)).toEqual({
          oldName: 'T',
          locations: [declared, ...uses].map(offset => ({ offset, length: 1 })),
        })
      }
      // Each of two type parameters has its own uses: as a type, as a type
      // argument and as a constructor.
      const a = program.indexOf('A: type')
      expect(rename(source, module, check, program.indexOf('keep(A') + 5)?.locations.map(l => l.offset)).toEqual([
        a, program.indexOf('a: A') + 3, program.indexOf('(A, B)') + 1, program.indexOf('keep(A') + 5,
      ])
      const b = program.indexOf('B: type')
      expect(rename(source, module, check, b)?.locations.map(l => l.offset)).toEqual([
        b, program.indexOf('b: B') + 3, program.indexOf('(A, B)') + 4, program.indexOf('B(b)'),
      ])
    })
  }

  test('a type parameter with the name of another generic\'s is that generic\'s own', () => {
    const two = 'func one(comptime T: type, x: T) -> T => x\nfunc two(comptime T: type, x: T, y: T) -> T => y\n'
    const { source, module, check } = setup(two)
    const second = two.indexOf('T: type', two.indexOf('func two'))
    expect(rename(source, module, check, two.indexOf('y: T') + 3)?.locations.map(l => l.offset)).toEqual([
      second, two.indexOf('x: T', second) + 3, two.indexOf('y: T') + 3, two.indexOf('-> T', second) + 3,
    ])
    expect(rename(source, module, check, two.indexOf('T: type'))?.locations.length).toBe(3)
  })

  test('examples/generics/minmax.ents: renaming a parameter of swap stays inside swap', async () => {
    const example = await Bun.file(new URL('../../examples/generics/minmax.ents', import.meta.url)).text()
    const { source, module, check } = setup(example)
    const swap = example.indexOf('func swap(')
    const end = example.indexOf('}', swap)
    const result = rename(source, module, check, example.indexOf('a.*', swap))
    expect(result?.locations.length).toBe(3)
    for (const location of result?.locations ?? []) {
      expect(location.offset).toBeGreaterThan(swap)
      expect(location.offset).toBeLessThan(end)
    }
  })
})

describe('inside a generic function', () => {
  const code = `func find(comptime T: type, xs: []T, x: T) -> u32 {
  for i, v in xs {
    let same = v == x
    return i when same
  }
  return xs.len
}
func never(comptime T: type, a: T) -> T => a
export func index_of(xs: []u64, x: u64) -> u32 => find(xs, x)
export func has_byte(xs: []u8, x: u8) -> bool => find(xs, x) < xs.len`

  // The owner's example: "x: T — in index_of(T = u32): u32; in index_of(T = f64): f64".
  test('hover shows a parameter, a local and their uses with the type declared and their type in each instance', () => {
    const { source, module, check } = setup(code)
    const at = (text: string, from = 0) => hover(source, module, check, code.indexOf(text, from))
    const each = (u64: string, u8: string) => [{ in: ['find(T = u64)'], type: u64 }, { in: ['find(T = u8)'], type: u8 }]
    expect(at('xs: []T')).toEqual({ name: 'xs', type: '[]T', kind: 'local', instances: each('[]u64', '[]u8') })
    expect(at('x: T')).toEqual({ name: 'x', type: 'T', kind: 'local', instances: each('u64', 'u8') })
    // Instances in which it is the same are listed together.
    expect(at('same =')).toEqual({ name: 'same', type: 'bool', kind: 'local', instances: [{ in: ['find(T = u64)', 'find(T = u8)'], type: 'bool' }] })
    expect(at('x\n', code.indexOf('v == x'))).toEqual({ name: 'x', type: 'T', kind: 'local', instances: each('u64', 'u8') })
    expect(at('xs.len')).toEqual({ name: 'xs', type: '[]T', kind: 'local', instances: each('[]u64', '[]u8') })
    // A local whose type is not written is shown in terms of T where the
    // instances differ as their type arguments do.
    expect(at('v in')).toEqual({ name: 'v', type: 'T', kind: 'local', instances: each('u64', 'u8') })
    expect(hoverText(at('x: T') as HoverResult)).toBe('local x: T — in find(T = u64): u64; in find(T = u8): u8')
  })

  test('a generic nothing has called shows its declarations as they are written, and its uses as them', () => {
    const { source, module, check } = setup(code)
    expect(hover(source, module, check, code.indexOf('a: T'))).toEqual({ name: 'a', type: 'T', kind: 'local' })
    expect(hover(source, module, check, code.indexOf('=> a') + 3)).toEqual({ name: 'a', type: 'T', kind: 'local' })
  })

  test('outside a generic nothing is looked up in an instance', () => {
    const { source, module, check } = setup(code)
    expect(hover(source, module, check, code.indexOf('xs: []u8'))).toEqual({ name: 'xs', type: '[]u8', kind: 'local' })
  })

  // A loop variable named like a function of the module hides it in the
  // loop's body only (5.2): after the loop the name calls the function, in a
  // generic too. At the merge of claude/dec-hover, which takes a name a
  // generic declares anywhere for its own, the call after the loop was shown
  // as a local of the generic, with a type per instance.
  test('a function a loop variable hides in its body is the function after it, in a generic too', () => {
    const program = `func scale() -> f64 => 2.0
func total(comptime T: type, xs: []T) -> f64 {
  let s: f64 = scale()
  for scale in 2 {
    s += scale to f64
  }
  return s * scale()
}
export func f(a: []u32, b: []f64) -> f64 => total(a) + total(b)
`
    const { source, module, check } = setup(program)
    const func = { name: 'scale', type: 'func() -> f64', kind: 'func' }
    for (const call of [program.indexOf('scale()', program.indexOf('let s')), program.indexOf('scale()', program.indexOf('return'))]) {
      expect(hover(source, module, check, call)).toEqual(func)
      expect(gotoDefinition(source, module, check, call)?.location.offset).toBe(program.indexOf('func scale'))
    }
    expect(hover(source, module, check, program.indexOf('scale to'))).toMatchObject({ name: 'scale', kind: 'local', type: 'u32#2' })
    const built = buildMeta(module, source)
    const lines = program.slice(0, program.indexOf('scale()', program.indexOf('return'))).split('\n')
    const hint = built.hints[`${lines.length - 1}:${lines.at(-1)!.length}`]
    expect(hint.instances).toBeUndefined()
    expect(hint.symbol !== undefined && built.symbols[hint.symbol].kind).toBe('func')
  })
})

describe('method calls', () => {
  const code = `func hash(k: []u8) -> u32 => k.len
func slot(comptime K: type, k: K, n: u32) -> u32 => k.hash() % n
func double(n: u32) -> u32 => n * 2
export func f(xs: []u8) -> u32 => xs.slot(4).double() + hash(xs)`

  test('hover on the name of a method shows the function called, and the call with its receiver it is', () => {
    const { source, module, check } = setup(code)
    expect(hover(source, module, check, code.indexOf('slot(4)'))).toEqual({
      name: 'slot', type: 'func(k: []u8, n: u32) -> u32', kind: 'generic', calls: 'slot(K = []u8)', as: 'slot(xs, 4)',
    })
    expect(hover(source, module, check, code.indexOf('double()') + 3)).toEqual({
      name: 'double', type: 'func(n: u32) -> u32', kind: 'func', as: 'double(xs.slot(4))',
    })
    expect(hoverText(hover(source, module, check, code.indexOf('slot(4)')) as HoverResult)).toBe(
      'generic slot: func(k: []u8, n: u32) -> u32 — slot(xs, 4); calls slot(K = []u8)',
    )
  })

  test('a call goes to the declaration of the function it means, and a method to its function', () => {
    const { source, module, check } = setup(code)
    const def = (text: string) => gotoDefinition(source, module, check, code.indexOf(text))?.location.offset
    expect(def('hash(xs)')).toBe(0)
    expect(def('slot(4)')).toBe(code.indexOf('func slot'))
    expect(def('double()')).toBe(code.indexOf('func double'))
  })

  test('the signature offered at a call is that of the function it means', () => {
    const { source, module, check } = setup(code)
    expect(signatureHelp(source, module, check, code.indexOf('hash(xs)'))).toEqual({
      name: 'hash',
      params: [{ name: 'k', type: '[]u8' }],
      returnType: 'u32',
    })
    expect(signatureHelp(source, module, check, code.indexOf('slot(4)'))?.params.map(p => p.type)).toEqual(['[]u8', 'u32'])
  })
})

// A generic's body is checked only in its instances. What a name there is,
// it is in an instance, and may be something else in the next: hover shows
// it as declared, in terms of the type parameters, and as it is in each
// instance, and references follow what each instance calls.
describe('what a generic is in each of its instances', () => {
  const code = `func eq_u32(a: u32, b: u32) -> bool => a == b
func eq_f64(a: f64, b: f64) -> bool => a == b
func index_of(comptime T: type, xs: []T, x: T, comptime eq: (T, T) -> bool) -> u32 {
  let first = xs[0] ?? x
  for i, y in xs {
    return i when eq(y, x)
  }
  return xs.len
}
func Box(comptime T: type) -> type => (v: T, n: u32)
func open(comptime T: type, b: Box(T)) -> T => b.v
data us = [1:u32, 2, 3]
data fs = [1.0:f64, 2.0]
export func f(b: Box(u32)) -> u32 => index_of(us, 2, eq_u32) + index_of(fs, 2.0, eq_f64) + open(b)
export func g(b: Box(f64)) -> f64 => open(b)
`
  const named = (generic: string, t: string) => generic === 'index_of' ? `index_of(T = ${t}, eq = eq_${t})` : `${generic}(T = ${t})`
  const each = (u32: string, f64: string, generic = 'index_of') => [{ in: [named(generic, 'u32')], type: u32 }, { in: [named(generic, 'f64')], type: f64 }]

  test('a parameter and a local: as declared, and in each instance', () => {
    const { source, module, check } = setup(code)
    const at = (text: string, n = 0) => hover(source, module, check, code.indexOf(text) + n)
    expect(hoverText(at('x: T') as HoverResult)).toBe('local x: T — in index_of(T = u32, eq = eq_u32): u32; in index_of(T = f64, eq = eq_f64): f64')
    expect(at('x)\n')).toEqual({ name: 'x', type: 'T', kind: 'local', instances: each('u32', 'f64') })
    // Not written: what it is in terms of T where the instances differ as T
    // does, and each type it is where they differ otherwise.
    expect(at('first =')).toEqual({ name: 'first', type: 'T', kind: 'local', instances: each('u32', 'f64') })
    // A field after a point is the member in each instance.
    expect(at('xs.len', 3)).toEqual({ name: 'len', type: 'u32', kind: 'field', instances: [{ in: ['index_of(T = u32, eq = eq_u32)', 'index_of(T = f64, eq = eq_f64)'], type: 'u32' }] })
    expect(at('b.v', 2)).toEqual({ name: 'v', type: 'T', kind: 'field', instances: each('u32', 'f64', 'open') })
  })

  test('a local of a struct type argument is that type parameter too', () => {
    // The instance holds Pt by its name, the local has the struct it names.
    const program = `type Pt = (q: i32, r: i32)
func twice(comptime T: type, a: T) -> T {
  let b = a
  return b
}
export func f(p: Pt, x: i32) -> i32 => twice(p).q + twice(x)
`
    const { source, module, check } = setup(program)
    expect(hover(source, module, check, program.indexOf('b = a'))).toEqual({
      name: 'b', type: 'T', kind: 'local', instances: [{ in: ['twice(T = Pt)'], type: 'Pt (2 slots)' }, { in: ['twice(T = i32)'], type: 'i32' }],
    })
  })

  test('a local whose types two type parameters follow alike is written with neither', () => {
    // T and U are bound alike in every instance: the copy z of b: U was
    // shown as a T, the first of them. Which one it is cannot be told from
    // the instances, and each type it is is shown instead.
    const alike = `func two(comptime T: type, comptime U: type, a: T, b: U) -> U {
  let z = b
  let w = a
  return z
}
export func f(x: u32) -> u32 => two(x, x)
export func g(x: f64) -> f64 => two(x, x)
`
    const both = [{ in: ['two(T = u32, U = u32)'], type: 'u32' }, { in: ['two(T = f64, U = f64)'], type: 'f64' }]
    const a = setup(alike)
    expect(hover(a.source, a.module, a.check, alike.indexOf('z ='))).toEqual({ name: 'z', type: 'u32 or f64', kind: 'local', instances: both })
    expect(hover(a.source, a.module, a.check, alike.indexOf('w ='))).toEqual({ name: 'w', type: 'u32 or f64', kind: 'local', instances: both })
    // An instance that binds them apart tells them apart.
    const apart = `${alike}export func h(x: u32, y: i64) -> i64 => two(x, y)\n`
    const b = setup(apart)
    expect(hover(b.source, b.module, b.check, apart.indexOf('z ='))?.type).toBe('U')
    expect(hover(b.source, b.module, b.check, apart.indexOf('w ='))?.type).toBe('T')
  })

  test('a type parameter: what each instance binds it to', () => {
    const { source, module, check } = setup(code)
    const t = { name: 'T', type: 'type', kind: 'type parameter', instances: each('u32', 'f64') }
    expect(hover(source, module, check, code.indexOf('T: type'))).toEqual(t)
    expect(hover(source, module, check, code.indexOf('[]T') + 2)).toEqual(t)
  })

  test('a call in the body: the function each instance calls', () => {
    const { source, module, check } = setup(code)
    expect(hover(source, module, check, code.indexOf('eq(y'))).toEqual({
      name: 'eq',
      type: '(T, T) -> bool',
      kind: 'comptime parameter',
      instances: each('eq_u32(a: u32, b: u32) -> bool', 'eq_f64(a: f64, b: f64) -> bool'),
    })
    // One function in every instance: nothing to list.
    expect(hover(source, module, check, code.indexOf('index_of(fs'))).toEqual({
      name: 'index_of', type: 'func(xs: []f64, x: f64) -> u32', kind: 'generic', calls: 'index_of(T = f64, eq = eq_f64)',
    })
  })

  test('a generic type: its parameters, its body and its applications; its own names in each application', () => {
    const { source, module, check } = setup(code)
    const box = {
      name: 'Box',
      type: 'generic type(comptime T: type) -> type => (v: T, n: u32)',
      kind: 'typefunc',
      instances: [{ in: ['Box(u32)'], type: '(v: u32, n: u32) (2 slots)' }, { in: ['Box(f64)'], type: '(v: f64, n: u32) (2 slots)' }],
    }
    expect(hover(source, module, check, code.indexOf('Box(comptime'))).toEqual(box)
    expect(hover(source, module, check, code.indexOf('Box(u32)'))).toEqual(box)
    const inBox = code.indexOf('func Box')
    expect(hover(source, module, check, code.indexOf('v: T', inBox))).toEqual({
      name: 'v', type: 'T', kind: 'field', instances: [{ in: ['Box(u32)'], type: 'u32' }, { in: ['Box(f64)'], type: 'f64' }],
    })
    expect(hover(source, module, check, code.indexOf('T: type', inBox))).toEqual({
      name: 'T', type: 'type', kind: 'type parameter', instances: [{ in: ['Box(u32)'], type: 'u32' }, { in: ['Box(f64)'], type: 'f64' }],
    })
  })

  test('a field inside the element of a pointer, a slice or an array is what each application makes it', () => {
    // Only the fields the body holds directly were shown per application:
    // k under [*] was shown as `field k: K` and nothing more.
    const program = `func Map(comptime K: type, comptime V: type) -> type => (items: [*](k: K, v: V), last: *[2](k: K, v: V), all: [](k: K), n: u32)
export func f(m: Map(u32, u8), q: Map(u64, f32)) -> u32 => m.n + q.n
`
    const { source, module, check } = setup(program)
    const at = (text: string) => hover(source, module, check, program.indexOf(text))
    const each = (a: string, b: string) => [{ in: ['Map(u32, u8)'], type: a }, { in: ['Map(u64, f32)'], type: b }]
    expect(at('k: K, v: V), last')).toEqual({ name: 'k', type: 'K', kind: 'field', instances: each('u32', 'u64') })
    expect(at('v: V), last')).toEqual({ name: 'v', type: 'V', kind: 'field', instances: each('u8', 'f32') })
    expect(at('v: V), all')).toEqual({ name: 'v', type: 'V', kind: 'field', instances: each('u8', 'f32') })
    expect(at('k: K), n')).toEqual({ name: 'k', type: 'K', kind: 'field', instances: each('u32', 'u64') })
  })

  test('an application made while declarations are collected is one too', () => {
    // A type alias is resolved before the module's declarations are all
    // known, and what is resolved then is not kept for the checker.
    const program = 'func Box(comptime T: type) -> type => (v: T, n: u32)\ntype BP = Box(u8)\nexport func f(b: BP) -> u8 => b.v\n'
    const { source, module, check } = setup(program)
    expect(hover(source, module, check, 0 + 'func '.length)?.instances).toEqual([{ in: ['Box(u8)'], type: '(v: u8, n: u32) (2 slots)' }])
  })

  test('past twelve instances the rest are counted', () => {
    const types = ['u8', 'u16', 'u32', 'u64', 'i8', 'i16', 'i32', 'i64', 'f32', 'f64', 'bool', '[]u8', '[]u16', '[]u32']
    const many = `func id(comptime T: type, x: T) -> T => x\n${types.map((t, i) => `export func f${i}(x: ${t}) -> ${t} => id(x)\n`).join('')}`
    const { source, module, check } = setup(many)
    const result = hover(source, module, check, many.indexOf('x: T'))
    expect(result?.instances?.map(i => i.type)).toEqual(types.slice(0, 12))
    expect(result?.more).toBe(2)
    expect(hoverText(result as HoverResult)).toEndWith('in id(T = []u8): []u8; and 2 more instances')
  })

  test('a name that is no call keeps the uses read off a generic\'s declaration', () => {
    // A comptime parameter's type is no part of the instance's copy: its
    // instances record no use of Pt there, and it is a use all the same.
    const program = `type Pt = (q: i32, r: i32)
func pick(comptime f: (Pt) -> bool, p: Pt) -> i32 => if f(p) { p.q } else { p.r }
func left(p: Pt) -> bool => p.q < p.r
export func g(p: Pt) -> i32 => pick(left, p)
`
    const { source, module, check } = setup(program)
    const uses = findReferences(source, module, check, program.indexOf('Pt'))?.references.map(r => r.offset)
    expect(uses).toContain(program.indexOf('(Pt) -> bool') + 1)
  })

  test('with no instance to go by, a comptime function parameter is found at its uses', () => {
    // Its uses were read off the declaration for a type parameter only: from
    // a call of `f` the editor found nothing to go to, rename or list.
    const lonely = 'func app(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(f(x))\n'
    const { source, module, check } = setup(lonely)
    const declared = lonely.indexOf('f: (T)')
    const uses = [lonely.indexOf('f(f'), lonely.indexOf('f(x)')]
    expect(gotoDefinition(source, module, check, uses[1])?.location.offset).toBe(declared)
    expect(findReferences(source, module, check, uses[0])?.references.map(r => r.offset)).toEqual(uses)
    expect(rename(source, module, check, declared)?.locations.map(l => l.offset)).toEqual([declared, ...uses])
    expect(hover(source, module, check, uses[0])).toEqual({ name: 'f', type: '(T) -> T', kind: 'comptime parameter' })
  })
})

describe('findReferences', () => {
  test('finds all references to a function', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)\nfunc test2() -> i32 => add(3, 4)`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('add')
    const result = findReferences(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.references.length).toBeGreaterThanOrEqual(2)
  })

  // A def's value is put where its name is written when the module is
  // parsed, and the checker sees only the value there: its uses were not
  // recorded, so a def was found at its declaration alone, could not be
  // renamed, and was reported as never used.
  test('a def is used where its name is written, also one whose value is an expression', () => {
    const code = "def n = 1 + 2\ndef nxt = 'a' + 1\nexport func f(c: u8) -> bool => c == nxt || n + n == 6\n"
    const { source, module, check } = setup(code)
    const uses = [code.indexOf('n + n'), code.indexOf('n == 6')]
    for (const at of [code.indexOf('n ='), ...uses]) {
      expect(gotoDefinition(source, module, check, at)).toEqual({ name: 'n', location: { offset: 0, length: 1 } })
      expect(findReferences(source, module, check, at)?.references.map(r => r.offset)).toEqual(uses)
      // Renamed where the name is written: `def n`, not `def`
      expect(rename(source, module, check, at)?.locations.map(l => l.offset)).toEqual([code.indexOf('n ='), ...uses])
    }
    const nxt = code.indexOf('== nxt') + 3
    expect(gotoDefinition(source, module, check, nxt)?.location.offset).toBe(code.indexOf('def nxt'))
    expect(findReferences(source, module, check, nxt)?.references.map(r => r.offset)).toEqual([nxt])
    expect(check.warnings).toEqual([])
  })

  test('a negated use of a def is the def', () => {
    const code = 'def k = 5\nexport func f() -> i32 => -k + k\n'
    const { source, module, check } = setup(code)
    const negated = code.indexOf('-k') + 1
    expect(gotoDefinition(source, module, check, negated)).toEqual({ name: 'k', location: { offset: 0, length: 1 } })
    expect(hover(source, module, check, negated)).toEqual({ name: 'k', type: 'int(5)', kind: 'def', value: '5' })
    expect(findReferences(source, module, check, code.indexOf('k ='))?.references.map(r => r.offset)).toEqual([negated, code.lastIndexOf('k')])
  })

  // #521: a build without tests said of everything only tests use that it is never used
  test('what only a test uses is used, whether or not the tests are checked', () => {
    const code = `
def k = 5
def spare = 6
data bytes = [1:u8, 2]
global total: u32 = 0
global last: u32 = 0
func helper(x: u32) -> u32 => x
func f(x: u32) -> u32 => helper(x)
func method(x: u32) -> u32 => x
func each(comptime T: int, x: T) -> T => kept(x)
func kept(comptime T: int, x: T) -> T => x
func unused() -> u32 => 1
test "outer" {
  test "inner" {
    let n: u32 = 1
    total = 2
    (last, n) = (n, 3)
    assert f(k) == 5 && bytes[0] == 1 && n.method() == 3 && each(n) == 3
  }
}`
    const module = parse(code).module!
    for (const includeTests of [true, false]) {
      const { errors, warnings } = typecheck(module, { includeTests })
      expect(errors).toEqual([])
      expect(warnings.map(w => w.message)).toEqual(["'spare' is never used", "'unused' is never used"])
    }
  })

  test('returns empty refs for unused symbol', () => {
    const code = `func unused() -> i32 => 42`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('unused')
    const result = findReferences(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.references.length).toBe(0)
  })
})

describe('documentSymbols', () => {
  test('lists all top-level declarations', () => {
    const code = `
def pi = 3:u32
global counter: i32 = 0
type Point = (x: i32, y: i32)
func add(a: i32, b: i32) -> i32 => a + b
export func main() {}
`
    const { source, module, check } = setup(code)
    const symbols = documentSymbols(source, module, check)

    const names = symbols.map(s => s.name)
    expect(names).toContain('pi')
    expect(names).toContain('counter')
    expect(names).toContain('Point')
    expect(names).toContain('add')
    expect(names).toContain('main')

    const main = symbols.find(s => s.name === 'main')!
    expect(main.exported).toBe(true)

    const add = symbols.find(s => s.name === 'add')!
    expect(add.exported).toBe(false)
    expect(add.kind).toBe('func')
  })
})

describe('signatureHelp', () => {
  test('returns function signature', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('add')
    const result = signatureHelp(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.name).toBe('add')
    expect(result!.params).toHaveLength(2)
    expect(result!.params[0].name).toBe('a')
    expect(result!.params[0].type).toBe('i32')
    expect(result!.params[1].name).toBe('b')
  })

  test('shows fields of the result type', () => {
    const code = `func reserve(size: u32) -> (offset: u32, len: u32) => (0, size)`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('reserve')
    const result = signatureHelp(source, module, check, offset)
    expect(result).not.toBeNull()
    expect(result!.returnType).toContain('offset')
    expect(result!.returnType).toContain('u32')
  })

  test('returns null for non-function', () => {
    const code = `global x: i32 = 0`
    const { source, module, check } = setup(code)

    const offset = code.indexOf('x')
    const result = signatureHelp(source, module, check, offset)
    expect(result).toBeNull()
  })
})

describe('workspaceSymbols', () => {
  test('finds symbols across multiple files', async () => {
    const fixtures = resolve(import.meta.dir, 'tests/fixtures/modular')
    const syms = await workspaceSymbols(fixtures)
    const names = syms.map(s => s.name)
    expect(names).toContain('add')
    expect(names).toContain('double')
    expect(syms.every(s => s.filePath !== undefined)).toBe(true)
  })

  test('filters by query string', async () => {
    const fixtures = resolve(import.meta.dir, 'tests/fixtures/modular')
    const syms = await workspaceSymbols(fixtures, 'add')
    expect(syms.length).toBeGreaterThan(0)
    expect(syms.every(s => s.name.toLowerCase().includes('add'))).toBe(true)
  })

  test('returns empty for no matches', async () => {
    const fixtures = resolve(import.meta.dir, 'tests/fixtures/modular')
    const syms = await workspaceSymbols(fixtures, 'zzz_nonexistent_zzz')
    expect(syms).toEqual([])
  })
})

describe('rename', () => {
  test('finds definition and all references', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)`
    const { source, module, check } = setup(code)

    const callOffset = code.lastIndexOf('add')
    const result = rename(source, module, check, callOffset)
    expect(result).not.toBeNull()
    expect(result!.oldName).toBe('add')
    // Definition + at least one reference
    expect(result!.locations.length).toBeGreaterThanOrEqual(2)
  })

  test('works from definition site', () => {
    const code = `func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)`
    const { source, module, check } = setup(code)

    const defOffset = code.indexOf('add')
    const result = rename(source, module, check, defOffset)
    expect(result).not.toBeNull()
    expect(result!.locations.length).toBeGreaterThanOrEqual(2)
  })

  test('returns null for non-identifier', () => {
    const code = `func test() -> i32 => 42`
    const { source, module, check } = setup(code)

    const result = rename(source, module, check, code.indexOf('('))
    expect(result).toBeNull()
  })

  // A type named in its own body, or in a type declared above it, was not
  // recorded as used there: renamed, the body still named it.
  test('a type where it names itself, and where a type above it names it', () => {
    const code = `type Node = (next: ?*Node, v: u32)
type Even = (odd: ?*Odd, v: u32)
type Odd = (even: ?*Even, v: u32)
export func f(n: Node, e: Even) -> u32 => n.v + e.v
`
    const { source, module, check } = setup(code)
    const at = (needle: string, from = 0) => code.indexOf(needle, from)
    expect(rename(source, module, check, at('Node ='))?.locations.map(l => l.offset)).toEqual([at('Node ='), at('Node,'), at('Node, e')])
    expect(rename(source, module, check, at('Odd ='))?.locations.map(l => l.offset)).toEqual([at('Odd ='), at('Odd,')])
  })

  // Checked with its program, an import of a generic type was renamed in
  // the quotes of the name it is exported by, and not where the signatures of
  // other imports name it.
  test('an imported generic type: its own name, and where imports name it', async () => {
    const lib = `export func Box(comptime T: type) -> type => (v: T)
export func open(comptime T: type, b: *Box(T)) -> T => b.v
`
    const main = `import "./lib" (
  "Box" func Box(comptime T: type) -> type
  "open" func open(comptime T: type, b: *Box(T)) -> T
)
export func f(b: *Box(u32)) -> u32 => b.open()
`
    const files = new Map([[resolve('/q/lib.ents'), lib], [resolve('/q/main.ents'), main]])
    const load = await loadModule('/q/main.ents', { readFile: async path => files.get(path) ?? null })
    const check = typecheckProgram(load.modules, load.entry.path).results.get(load.entry.path)!
    const own = main.indexOf('Box(comptime')
    expect(rename(main, load.entry.module, check, own)?.locations.map(l => l.offset)).toEqual([own, main.indexOf('Box(T)'), main.indexOf('Box(u32)')])
  })
})

// A field is renamed where its struct declares it and where the module names
// it: after a point, in a pattern, in a constructor or a literal given for the
// struct. Which struct is the one the value has where it is named: two types
// with the same fields are two structs.
describe('renaming a field', () => {
  const places = (r: { locations: { offset: number; field?: true }[] } | null) => r?.locations.map(l => (l.field ? `${l.offset}f` : `${l.offset}`))

  test('generic result fields hover by declaration even without a local of that name', () => {
    const pair = 'func pair(comptime T:type, n:T) -> (out:T, b:T) => (n,n)'
    for (const code of [
      pair,
      `${pair}\nexport func f() -> u32 => pair(u32, 1).out`,
      'func pair(comptime T:type, n:T) -> ((out:T, b:T)) => (n,n)',
    ]) {
      const { source, module, check } = setup(code)
      expect(check.errors).toEqual([])
      for (const name of ['out', 'b']) {
        const at = code.indexOf(`${name}:T`)
        expect(hover(source, module, check, at)).toEqual({ name, type: 'T', kind: 'field' })
        expect(check.references.has(at)).toBe(false)
      }
    }
  })

  test('a generic result field leaves the module name in scope in the body', () => {
    const { source, module, check } = setup('global out: u32 = 0\nfunc pair(comptime T:type, n:T) -> (out:T, b:u32) => (n,out)')
    expect(check.errors).toEqual([])
    expect(hover(source, module, check, source.indexOf('out:T'))).toMatchObject({ kind: 'field', type: 'T' })
    expect(hover(source, module, check, source.lastIndexOf('out'))).toMatchObject({ kind: 'global', type: 'u32' })
  })

  test('a result field does not hover as the comptime parameter of its name', () => {
    const code = `func pair(comptime n: u32, x: u32) -> (n: u64, x: u32) => (n: n, x: x)
export func f() -> u64 => pair(3, 2).n`
    const { source, module, check } = setup(code)
    expect(check.errors).toEqual([])
    const field = code.indexOf('n: u64')
    expect(hover(source, module, check, field)).toEqual({ name: 'n', type: 'u64', kind: 'field' })
    const meta = buildMeta(module, source, { checkResult: check })
    const hint = meta.hints[`0:${field}`]
    expect(hint.field).toBe(true)
    expect(hint.symbol).toBeUndefined()
    expect(meta.types[hint.type].type).toBe('u64')
    expect(hover(source, module, check, code.indexOf('n, x: x'))?.kind).toBe('value parameter')
  })

  test('renaming a result field preserves local bindings', () => {
    const code = `func pair(n: u32) -> (count: u32, clipped: bool) {
  count = n
  return (count:, clipped: false)
}
export func f() -> u32 {
  let (count:, clipped:) = pair(1)
  return if clipped { pair(2).count } else { count }
}
`
    const { source, module, check } = setup(code)
    const declared = code.indexOf('count: u32')
    const expected = [`${declared}`, `${code.indexOf('count =')}`, `${code.indexOf('count:,')}`, `${code.lastIndexOf('count:,')}f`, `${code.indexOf('.count') + 1}f`]
    for (const at of [declared, code.indexOf('.count') + 1]) {
      const found = rename(source, module, check, at)
      expect(places(found)).toEqual(expected)
      expect(found?.declared).toEqual([{ file: null, offset: declared }])
    }
    // At the shorthand the name is the variable it binds
    expect(places(rename(source, module, check, code.lastIndexOf('count:,')))).toEqual([`${code.lastIndexOf('count:,')}`, `${code.lastIndexOf('count')}`])
  })

  // A value of a type parameter has no fields (8.3): what a generic names
  // after a point is a field of a type its body writes, the same in every
  // instance.
  test('in a generic, a field of the struct each instance has', () => {
    const code = `type A = (count: u32, at: u32)
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)
func size(comptime T: type, v: *Vec(T)) -> u32 => v.len
export func f(v: *Vec(u8), w: *Vec(u32), a: A) -> u32 => size(v) + size(w) + a.count + a.at
`
    const { source, module, check } = setup(code)
    expect(check.errors).toEqual([])
    // Each application of Vec has the field its body declares
    const len = [`${code.indexOf('len: u32')}f`, `${code.indexOf('v.len') + 2}f`]
    expect(places(rename(source, module, check, code.indexOf('v.len') + 2))).toEqual(len)
    expect(places(rename(source, module, check, code.indexOf('len: u32')))).toEqual(len)
    expect(places(rename(source, module, check, code.indexOf('count: u32, at')))).toEqual([`${code.indexOf('count: u32, at')}f`, `${code.indexOf('a.count') + 2}f`])
    expect(places(rename(source, module, check, code.indexOf('a.at') + 2))).toEqual([`${code.indexOf('at: u32')}f`, `${code.indexOf('a.at') + 2}f`])
  })

  test("a field of another module's struct is renamed there and here", async () => {
    const lib = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    const main = 'import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nexport func f() -> u32 => pair(3).count\n'
    const files = new Map([[resolve('/q/lib.ents'), lib], [resolve('/q/main.ents'), main]])
    const load = await loadModule('/q/main.ents', { readFile: async path => files.get(path) ?? null })
    const results = typecheckProgram(load.modules, load.entry.path).results
    const check = results.get(load.entry.path)!
    // From main.ents: its places, and where lib.ents declares it, which is
    // renamed there (#739)
    const here = rename(main, load.entry.module, check, main.indexOf('.count') + 1)
    expect([here?.refused, places(here)]).toEqual([undefined, [`${main.indexOf('count:')}f`, `${main.indexOf('.count') + 1}f`]])
    expect(here?.declared).toEqual([{ file: resolve('/q/lib.ents'), offset: lib.indexOf('count:') }])
    // lib.ents names it where it declares it and where its literal gives it
    const own = load.modules.get(resolve('/q/lib.ents'))!
    const there = rename(lib, own.module, results.get(resolve('/q/lib.ents'))!, lib.indexOf('count:'))
    expect(places(there)).toEqual([`${lib.indexOf('count:')}f`, `${lib.indexOf('count: n')}f`])
  })
})

// Names a function declares for itself were recorded by name, one place per
// name for the whole module: from where one is defined the editor found the
// last of its name (another loop's, another function's parameter), a
// parameter took over the global it is spelled like, the binding of an if
// let was defined at the value it is taken from, and the index and value of
// a for were one name. The fields of a type, after a point and in a named
// argument were looked up by name too.
describe('each name where it is defined', () => {
  const code = `global x: u32 = 7
type Pt = (x: i32, y: i32)
func scale(y: u32) -> u32 => y * x
export func f(p: Pt, xs: []u32, o: ?*u32, w: ?*u64) -> u64 {
  let s: u64 = (p.x + Pt(x: 1, y: 2).y) as u64
  for i, /* each */ v in xs {
    s += (v * i) as u64
  }
  for i in 3 {
    s += i as u64
  }
  if let q = o {
    s += q.* as u64
  }
  if let q = w {
    s += q.*
  }
  let (x: a, y:) = p
  return s + (a + y) as u64 + scale(2) as u64
}
export func g(x: u8, i: u64) -> u64 => x as u64 + i
`
  const { source, module, check } = setup(code)
  // The offset of `text`, or of `name` in it, from the n-th line on
  const at = (line: number, text: string, name = text) => {
    const from = code.split('\n').slice(0, line - 1).join('\n').length
    const found = code.indexOf(text, from)
    expect(found).toBeGreaterThanOrEqual(0)
    return found + text.indexOf(name)
  }
  const offsets = (r: { locations: { offset: number }[] } | null) => r?.locations.map(l => l.offset)
  // A local or parameter: found from its definition and from each use
  const local = (name: string, def: number, uses: number[], type: string) => {
    for (const offset of [def, ...uses]) {
      expect(gotoDefinition(source, module, check, offset)).toEqual({ name, location: { offset: def, length: name.length } })
      expect(findReferences(source, module, check, offset)?.references.map(r => r.offset)).toEqual(uses)
      expect(offsets(rename(source, module, check, offset))).toEqual([def, ...uses])
      expect(hover(source, module, check, offset)).toEqual({ name, type, kind: 'local' })
    }
  }

  test('a local is itself, and not the last of its name in the module', () => {
    local('i', at(6, 'for i', 'i'), [at(7, 'i)')], 'u32')
    local('i', at(9, 'for i', 'i'), [at(10, 'i as')], 'u32#3')
    local('i', at(21, 'i: u64'), [at(21, '+ i', 'i')], 'u64')
    local('s', at(5, 's: u64'), [7, 10, 13, 16, 19].map(line => at(line, 's ')), 'u64')
  })

  test('the binding of an if let is defined at its name, not at the value', () => {
    local('q', at(12, 'q = o'), [at(13, 'q.*')], '*u32')
    local('q', at(15, 'q = w'), [at(16, 'q.*')], '*u64')
    local('o', at(4, 'o: ?'), [at(12, 'o {')], '?*u32')
  })

  test('the index and the value of a for are two names', () => {
    local('i', at(6, 'for i', 'i'), [at(7, 'i)')], 'u32')
    local('v', at(6, 'v in'), [at(7, 'v *')], 'u32')
  })

  test('the variables of a pattern with named parts are each its own', () => {
    local('a', at(18, 'a, y:'), [at(19, 'a +')], 'i32')
    local('y', at(18, 'y:)'), [at(19, 'y)')], 'i32')
  })

  test('a parameter named like a global is the parameter, and the global stays the global', () => {
    local('x', at(21, 'x: u8'), [at(21, 'x as')], 'u8')
    const global = at(1, 'x')
    for (const offset of [global, at(3, 'x\n')]) {
      expect(hover(source, module, check, offset)).toEqual({ name: 'x', type: 'u32', kind: 'global' })
      expect(gotoDefinition(source, module, check, offset)?.location.offset).toBe(global)
      expect(offsets(rename(source, module, check, offset))).toEqual([global, at(3, 'x\n')])
    }
    local('y', at(3, 'y: u32'), [at(3, 'y *')], 'u32')
  })

  // A set wrote to the variable with no record of it: with the module's
  // names looked up by name, its targets were the last variable of their
  // name anywhere, and a rename from the variable left them as they were.
  test('the variables a pattern assignment assigns are uses of them', () => {
    const program = `func pair(n: u32) -> (u32, u32) => (n, n + 1)
export func f(n: u32) -> u32 {
  let a: u32 = 0
  let b: u32 = 0
  (a, b) = pair(n)
  (x: a, y: b) = (x: b, y: a)
  return a + b
}
export func g(a: u32) -> u32 => a
`
    const { source, module, check } = setup(program)
    const a = program.indexOf('a: u32 = 0')
    const uses = [program.indexOf('a, b) ='), program.indexOf('a, y: b)'), program.indexOf('a)\n'), program.indexOf('a + b')]
    for (const offset of [a, ...uses]) {
      expect(gotoDefinition(source, module, check, offset)?.location.offset).toBe(a)
      expect(rename(source, module, check, offset)?.locations.map(l => l.offset)).toEqual([a, ...uses])
      expect(hover(source, module, check, offset)).toEqual({ name: 'a', type: 'u32', kind: 'local' })
    }
  })

  test('a parameter and a result field of the same name are renamed separately', () => {
    const code = `func step(acc: u64) -> (acc: u64, n: u32) => (acc: acc * 3, n: 1)
export func f() -> u64 => step(1).acc`
    const { source, module, check } = setup(code)
    const param = code.indexOf('acc:')
    const use = code.indexOf('acc *')
    const field = code.indexOf('acc:', param + 1)
    const fields = [field, code.indexOf('acc: acc'), code.lastIndexOf('acc')]
    for (const at of [param, use]) {
      expect(gotoDefinition(source, module, check, at)?.location.offset).toBe(param)
      expect(rename(source, module, check, at)?.locations.map(l => l.offset)).toEqual([param, use])
    }
    for (const at of fields) {
      expect(rename(source, module, check, at)?.locations.map(l => l.offset)).toEqual(fields)
    }
  })

  // Each test may declare a data or a def of a name another test declares
  // (examples/crypto/ed25519/ed25519.ents: two tests, each with its `data tv1-privkey`).
  // From its name, by name, each one was the last of them in the module.
  test('a data a test declares is its own, also from its name', () => {
    const program = `export func f() -> u32 => 1
test "one" {
  data b: *[2]u32 = [1, 2]
  assert b[0] == 1
}
test "two" {
  data b: *[2]u32 = [3, 4]
  assert b[1] == 4
}
`
    const { source, module, check } = setup(program)
    const first = program.indexOf('data b')
    const second = program.lastIndexOf('data b')
    for (const [decl, use] of [[first, program.indexOf('b[0]')], [second, program.indexOf('b[1]')]]) {
      for (const offset of [decl + 'data '.length, use]) {
        expect(gotoDefinition(source, module, check, offset)?.location.offset).toBe(decl)
        expect(rename(source, module, check, offset)?.locations.map(l => l.offset)).toEqual([decl + 'data '.length, use])
      }
    }
  })

  test('a field is not a name of the module or a parameter spelled the same', () => {
    // In the type, in a named argument, in a pattern: no type, and defined
    // where its struct declares it
    for (const field of [at(2, 'x: i32'), at(2, 'y: i32'), at(5, 'x: 1'), at(5, 'y: 2'), at(18, 'x: a')]) {
      expect(hover(source, module, check, field)).toBeNull()
      expect(gotoDefinition(source, module, check, field)?.location.offset).toBe(rename(source, module, check, field)!.declared![0].offset)
      // Its references are the field's own places, those rename has
      expect(fieldPlaces(source, module, check, field)).toEqual(offsetsOf(rename(source, module, check, field)!.locations))
    }
    // After a point: the member's type, and where its struct declares it
    expect(hover(source, module, check, at(5, 'p.x', 'x'))).toEqual({ name: 'x', type: 'i32', kind: 'field' })
    expect(hover(source, module, check, at(5, ').y', 'y'))).toEqual({ name: 'y', type: 'i32', kind: 'field' })
    expect(gotoDefinition(source, module, check, at(5, 'p.x', 'x'))?.location.offset).toBe(at(2, 'x: i32'))
    // Renamed, a field is renamed where Pt declares it and where it is named,
    // and the global x and the parameter y are not. (The shorthand y: in the
    // pattern names the field too: renamed from there, it is the variable.)
    const x = [at(2, 'x: i32'), at(5, 'p.x', 'x'), at(5, 'x: 1'), at(18, 'x: a')]
    const y = [at(2, 'y: i32'), at(5, 'y: 2'), at(5, ').y', 'y'), at(18, 'y:)', 'y')]
    for (const [places, from] of [[x, x], [y, y.slice(0, 3)]]) {
      for (const offset of from) {
        const found = rename(source, module, check, offset)
        expect(offsets(found)).toEqual(places)
        expect(found?.declared).toEqual([{ file: null, offset: places[0] }])
        expect(found?.locations.every((l) => l.field)).toBe(true)
      }
    }
  })
})

// Issue #43: the name of an elif let was not bound, so the editor had no
// variable to show at it or at its uses.
describe('the binding of an elif let', () => {
  const code = `data cells = [7:u32, 8]
export func f(c: bool, o: ?*u32, i: u32) -> u32 {
  if c {
    return 1
  } elif let q = o {
    return q.*
  } elif let q = cells[i] {
    return q + 1
  }
  return 0
}
`
  const { source, module, check } = setup(code)
  const at = (text: string, name = text) => code.indexOf(text) + text.indexOf(name)

  test('is a local defined at its name, seen in its branch', () => {
    for (const [def, use, type] of [[at('q = o', 'q'), at('q.*'), '*u32'], [at('q = cells', 'q'), at('q + 1'), 'u32']] as const) {
      for (const offset of [def, use]) {
        expect(gotoDefinition(source, module, check, offset)).toEqual({ name: 'q', location: { offset: def, length: 1 } })
        expect(findReferences(source, module, check, offset)?.references.map(r => r.offset)).toEqual([use])
        expect(rename(source, module, check, offset)?.locations.map(l => l.offset)).toEqual([def, use])
        expect(hover(source, module, check, offset)).toEqual({ name: 'q', type, kind: 'local' })
      }
    }
  })

  test('has a type hint where it is defined', () => {
    const built = buildMeta(module, source)
    const symbols = built.symbols.filter(s => s.name === 'q').map(s => built.types[s.type]?.type)
    expect(symbols).toEqual(['*u32', 'u32'])
  })
})

describe('a value too large to hold', () => {
  test('is one error, and the editor shows its name without laying it out', () => {
    // s would be 2^30 registers: its hover counted them to say how many slots it takes.
    const code = 'func f(s: (a: (b: [1073741824]u8), c: u8)) -> u8 => s.c\n'
    const result = parse(code)
    const check = typecheck(result.module!)
    expect(check.errors.map((e) => e.message)).toEqual([
      "type '(a: (b: [1073741824]u8), c: u8)' is too large: written out in full it has more than 65536 parts",
    ])
    expect(hover(code, result.module!, check, code.indexOf('s:'))?.name).toBe('s')
    expect(hover(code, result.module!, check, code.indexOf('s.c'))?.name).toBe('s')
  })
})

describe('a function with a type that did not resolve, as written', () => {
  for (const type of ['Nope', '[bad]u8', 'u8#300']) {
    test(`a single result field keeps ${type} at the declaration and call`, () => {
      const { source, module, check } = setup(`func u(x: u32) -> (r: ${type}) => x\nfunc f() { u(1) }`)
      expect(check.errors).toHaveLength(1)
      for (const at of [source.indexOf('u(x'), source.indexOf('u(1)')]) {
        expect(signatureHelp(source, module, check, at)?.returnType).toBe(`(r: ${type})`)
        expect(hover(source, module, check, at)?.type).toEndWith(`(x: u32) -> (r: ${type})`)
      }
      expect(documentSymbols(source, module, check).find(s => s.name === 'u')?.type).toBe(`func(x: u32) -> (r: ${type})`)
    })
  }

  const code = 'func u(p: Nope) -> Nope => p\nfunc z(\n  a: u32,\n  b: Nope\n) -> u32 => a\nfunc G(comptime U: type) -> type => (v: U)\nfunc G(comptime U: type) -> type => (w: U)\nexport func f() -> u32 => u(1) + z(1, 2)\n'
  const result = parse(code)
  const check = typecheck(result.module!)
  test('signature help shows it at a call as at its name', () => {
    expect(signatureHelp(code, result.module!, check, code.indexOf('u(1)'))).toEqual({ name: 'u', params: [{ name: 'p', type: 'Nope' }], returnType: 'Nope' })
    expect(signatureHelp(code, result.module!, check, code.indexOf('u(p'))).toEqual({ name: 'u', params: [{ name: 'p', type: 'Nope' }], returnType: 'Nope' })
  })
  test('signature help at a call shows the function the call means as written', () => {
    // A method call, a call of a function with a parameter of its own, an instance of a
    // generic, a test's own function, and the module function called beside it
    const text = 'func v(a: u32, b: Nope) -> u32 => a\nfunc w(a: u32, b: Nope2) -> u32 => a\nfunc gen(comptime T: type, x: T, y: Nope) -> T => x\nfunc u(p: Nope) -> u32 => 0\nexport func f(z: u32) -> u32 => z.v(3) + w(z, 1) + gen(z, 1) + u(1)\ntest "t" {\n  func tu(q: Nope3, r: u32) -> u32 => r\n  assert tu(1, 2) == 2\n}\n'
    const parsed = parse(text)
    const checked = typecheck(parsed.module!)
    const at = (call: string) => signatureHelp(text, parsed.module!, checked, text.indexOf(call))
    expect(at('v(3)')?.params).toEqual([{ name: 'a', type: 'u32' }, { name: 'b', type: 'Nope' }])
    expect(at('w(z, 1)')?.params).toEqual([{ name: 'a', type: 'u32' }, { name: 'b', type: 'Nope2' }])
    expect(at('gen(z, 1)')?.params).toEqual([{ name: 'x', type: 'u32' }, { name: 'y', type: 'Nope' }])
    expect(at('tu(1, 2)')?.params).toEqual([{ name: 'q', type: 'Nope3' }, { name: 'r', type: 'u32' }])
    expect(at('u(1)')?.params).toEqual([{ name: 'p', type: 'Nope' }])
  })
  test('the outline lists it on one line, however many it is written over', () => {
    const symbols = documentSymbols(code, result.module!, check)
    expect(symbols.find((s) => s.name === 'z')?.type).toBe('func(a: u32, b: Nope) -> u32')
  })
  test('a generic type declared second answers nothing at its name, and is listed with no type', () => {
    const second = code.indexOf('G(comptime', code.indexOf('G(comptime') + 1)
    expect(hover(code, result.module!, check, second)).toBeNull()
    expect(findReferences(code, result.module!, check, second)).toBeNull()
    expect(gotoDefinition(code, result.module!, check, second)).toBeNull()
    expect(documentSymbols(code, result.module!, check).filter((s) => s.name === 'G').map((s) => s.type)).toEqual(['generic type(comptime U: type) -> type => (v: U)', ''])
  })
})

// A word of a comment or of a string is text: no query reads it as a name
// (the CLI's file:line:col, and the editor's hover and go-to-definition).
describe('words that are text', () => {
  const code = `data msg = "size // n"\nfunc size(n: i32) -> i32 => n + 1 // size of n\n/* size */ export func f() -> i32 => size(1)`
  const { source, module, check } = setup(code)
  const at = (word: string, nth: number) => {
    let i = -1
    for (let k = 0; k <= nth; k++) i = code.indexOf(word, i + 1)
    return i
  }

  test('in a comment', () => {
    expect(hover(source, module, check, at('size', 2))).toBeNull()
    expect(gotoDefinition(source, module, check, at('size', 3))).toBeNull()
    expect(findReferences(source, module, check, code.indexOf('of n') + 3)).toBeNull()
  })

  test('in a string, a // in it too', () => {
    expect(hover(source, module, check, at('size', 0))).toBeNull()
    expect(hover(source, module, check, at('size', 1))?.kind).toBe('func')
  })

  test('code after them is still read', () => {
    expect(hover(source, module, check, at('size', 4))?.kind).toBe('func')
    expect(hover(source, module, check, at('msg', 0))?.kind).toBe('data')
  })
})

// A function and a generic a test imports, at their calls (12.4)
describe('what a test imports, at a call', () => {
  const text = `test "t" {
  import "env" "h" func h(x: u32, y: Nope) -> u32
  import "env" "k" func k(x: u32) -> u32
  import "./lib" ( "pick" func f(comptime T: type, x: T) -> T )
  assert h(1, 2) == k(3) + f(u32, 4)
}
`
  const parsed = parse(text)
  const checked = typecheck(parsed.module!)
  test('hover shows it as a function, as written where a type did not resolve', () => {
    const at = (call: string) => hover(text, parsed.module!, checked, text.indexOf(call))
    expect(at('h(1, 2)')).toMatchObject({ name: 'h', kind: 'func', type: 'func(x: u32, y: Nope) -> u32' })
    expect(at('k(3)')).toMatchObject({ name: 'k', kind: 'func', type: 'func(x: u32) -> u32' })
    expect(at('f(u32, 4)')).toMatchObject({ name: 'f', kind: 'generic' })
  })
  test('signature help shows its signature, an instance\'s for a generic', () => {
    const at = (call: string) => signatureHelp(text, parsed.module!, checked, text.indexOf(call))
    expect(at('h(1, 2)')?.params).toEqual([{ name: 'x', type: 'u32' }, { name: 'y', type: 'Nope' }])
    expect(at('f(u32, 4)')?.params).toEqual([{ name: 'x', type: 'u32' }])
  })
})

describe('renaming a field in a generic body', () => {
  // #282: a body with no instance is not checked, and names the field still
  test('edits one that has no instance, where its struct is known', () => {
    const program = `type P = (n: u32, x: u32)
func mk0(comptime T: type, x: u32) -> P => P(n: 1, x: x)
func mk1(comptime T: type, x: u32) -> P => P(n: 1, x: x)
export func c(x: u32) -> u32 => mk1(u8, x).n
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    expect(offsets).toEqual([
      field,
      program.indexOf('n: 1'),
      program.indexOf('n: 1', program.indexOf('func mk1')),
      program.indexOf('.n') + 1,
    ])
  })
  test('edits a field of a parameter whose type is written', () => {
    const program = `type P = (n: u32, x: u32)
func get(comptime T: type, p: *P, t: T) -> u32 => p.n
export func c(p: *P) -> u32 => p.n
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    expect(offsets).toEqual([field, program.indexOf('.n') + 1, program.lastIndexOf('.n') + 1])
  })
  test('edits a field reached through a value only a check knows the type of', () => {
    const program = `type P = (n: u32, x: u32)
func mk(x: u32) -> P => P(n: x, x: x)
func pick(comptime T: type, comptime before: (T, T) -> bool, x: u32, t: T, u: T) -> u32 {
  let p = mk(x)
  let q = if before(t, u) { mk(x) } else { p }
  for k in 3 { q = mk(k) }
  return mk(x).n + p.n + q.n + [p][0].n
}
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    const uses = [...program.matchAll(/\.n\b/g)].map((m) => (m.index ?? 0) + 1)
    expect(uses.length).toBe(4)
    expect(offsets).toEqual([field, program.indexOf('n: x'), ...uses])
  })
  test('edits a field of a constructor\'s, a call\'s and a method\'s result', () => {
    const program = `type P = (n: u32, x: u32)
func mk(x: u32) -> P => P(n: x, x: x)
func next(p: P) -> P => P(n: p.n + 1, x: p.x)
func g(comptime T: type, t: T, x: u32) -> u32 => P(n: 1, x: 0).n + mk(x).n + mk(x).next().n
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset).sort((a, b) => a - b)
    const named = [...program.matchAll(/\bn\b(?=:)|(?<=\.)n\b/g)].map((m) => m.index ?? 0)
    expect(named.length).toBe(8)
    expect(offsets).toEqual(named)
  })
  test('a generic nothing instantiates says nothing and makes nothing', () => {
    const program = `type P = (n: u32, x: u32)
func g(comptime T: int, comptime k: u32, t: T) -> T {
  let s = "text"
  let a = [t; k]
  return max(t, a[0])
}
export func f(x: u32) -> u32 => x
`
    const { check } = setup(program)
    expect(check.errors).toEqual([])
    expect(check.warnings.map(w => w.message)).toEqual(["'g' is never used"])
    expect(check.instances).toEqual([])
  })
  test('edits a field of a parameter whose type is an alias, of the struct or of a pointer to it', () => {
    const program = `type P = (n: u32, x: u32)
type Q = P
type R = Q
type Ptr = *P
type Ptr2 = Ptr
func Box(comptime T: type) -> type => (v: T, at: *P)
func get(comptime T: type, a: Q, b: R, c: Ptr, d: Ptr2, e: *R, f: Box(u8), t: T) -> u32 => a.n + b.n + c.n + d.n + e.n + f.at.n
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    const uses = [...program.matchAll(/\.n\b/g)].map((m) => (m.index ?? 0) + 1)
    expect(uses.length).toBe(6)
    expect(offsets).toEqual([field, ...uses])
  })
  test('edits a field reached through .*, parentheses or a field of a field', () => {
    const program = `type P = (n: u32, x: u32)
type Q = (at: P, ptr: *P)
func get(comptime T: type, p: *P, q: *Q, t: T) -> u32 => p.n + p.*.n + (p).n + (p.*).n + q.at.n + q.ptr.n + q.*.ptr.*.n
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('n: u32')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    const uses = [...program.matchAll(/\.n\b/g)].map((m) => (m.index ?? 0) + 1)
    expect(uses.length).toBe(7)
    expect(offsets).toEqual([field, ...uses])
  })
  test("edits a variant's payload field in one that has no instance", () => {
    const program = `enum Color { Rgb(r: u8, g: u8), Off }
func mk(comptime T: type, v: u8) -> Color => Rgb(r: v, g: 0)
`
    const { source, module, check } = setup(program)
    const field = program.indexOf('r: u8')
    const offsets = rename(source, module, check, field)?.locations.map(l => l.offset)
    expect(offsets).toEqual([field, program.indexOf('r: v')])
  })
})

describe('a look at a generic nothing instantiates', () => {

  // What a look added is taken out by the keys it added: the looks at a
  // module of 4 times the generics, and so of tables 4 times as large, take
  // back about 4 times the entries.
  test('takes back what grows with the look, not with the module', () => {
    const taken = (n: number) => {
      const source = Array.from({ length: n }, (_, k) => `func f${k}(x: u32) -> u32 => x + ${k}\nfunc g${k}(comptime T: type, t: T, x: u32) -> u32 => f${k}(x)\n`).join('')
      const module = parse(source).module
      if (!module) throw new Error('parse')
      const before = lookChecks.taken
      typecheck(module)
      return lookChecks.taken - before
    }
    const [small, large] = [taken(250), taken(1000)]
    expect(small).toBeGreaterThan(0)
    expect(large).toBeLessThanOrEqual(4 * small + 16)
    // (a long source: a slow runner needs more than the default 5 s, #607)
  }, 30_000)

  // A field a look sees declared (a literal that makes its own struct) is
  // renamed with its uses, from either
  test('keeps the fields it sees declared', () => {
    const program = `func g(comptime T: type, t: T, a: u32) -> u32 {
  let x = (n: a, m: a)
  return x.n
}
export func f(a: u32) -> u32 => a
`
    const { source, module, check } = setup(program)
    const label = program.indexOf('n: a')
    const use = program.indexOf('x.n') + 2
    const places = (at: number) => rename(source, module, check, at)?.locations.map((l) => l.offset).sort((p, q) => p - q)
    expect(places(use)).toEqual([label, use])
    expect(places(label)).toEqual([label, use])
  })

  // A generic it calls is known by its signature, with no instance made
  test('knows what a generic it calls gives', () => {
    const program = `type P = (n: u32, m: u32)
func make(comptime k: u32, a: u32) -> P => P(n: a, m: k)
func g(comptime k: u32, a: u32) -> u32 => make(k, a).n
export func f(a: u32) -> u32 => a
`
    const { source, module, check } = setup(program)
    expect(check.errors).toEqual([])
    const use = program.indexOf(').n') + 2
    const places = rename(source, module, check, program.indexOf('n: u32'))?.locations.map((l) => l.offset) ?? []
    expect(places.includes(use)).toBe(true)
  })

  // An application of a generic type a look makes of its stand-ins is
  // taken back, also where the same type was applied before it
  test('takes back the applications it makes', () => {
    const program = `func Vec(comptime n: u32) -> type => (a: [n]u32)
export func f(v: Vec(2)) -> u32 => 0
func g(comptime n: u32) -> u32 => sizeof(Vec(n))
`
    const { check } = setup(program)
    expect(check.errors).toEqual([])
    expect([...check.applications.values()].flat().map((a) => a.shown)).toEqual(['Vec(2)'])
  })

  test('only adds to what the checker holds', async () => {
    const root = join(import.meta.dir, '../..')
    lookChecks.appendOnly = true
    try {
      setup(`type P = (n: u32, x: u32)
func mk(x: u32) -> P => P(n: x, x: x)
func pick(comptime T: type, comptime before: (T, T) -> bool, x: u32, t: T, u: T) -> u32 {
  let p = mk(x)
  let q = if before(t, u) { mk(x) } else { p }
  for k in 3 { q = mk(k) }
  return mk(x).n + p.n + q.n + [p][0].n
}
`)
      let files = 0
      for (const dir of ['lib', 'examples']) {
        for await (const file of new Glob('**/*.ents').scan(join(root, dir))) {
          const path = join(root, dir, file)
          const load = await loadModule(path)
          if (load.errors.length === 0) typecheckProgram(load.modules, path)
          files++
        }
      }
      expect(files).toBeGreaterThan(50)
    } finally {
      lookChecks.appendOnly = false
    }
    // Every program of the repository: slower on CI's machines
  }, 180000)
})
