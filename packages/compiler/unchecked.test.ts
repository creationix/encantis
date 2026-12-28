// What a program is taken at its word for (encantis check --unchecked, #801)

import { describe, expect, test } from 'bun:test'
import { basename } from 'node:path'
import { typecheckProgram } from './checker'
import { loadFiles } from './test-utils'
import { UNCHECKED, uncheckedPlaces } from './unchecked'

async function places(files: Record<string, string>): Promise<string[]> {
  const { load, path } = await loadFiles(files)
  const { errors, results } = typecheckProgram(load.modules, path, { includeTests: false })
  expect(errors).toEqual([])
  return uncheckedPlaces([...load.modules].map(([p, m]) => [p, m.module] as const), results).map(({ path: p, offset, what }) => {
    const source = load.modules.get(p)?.source as string
    return `${basename(p)}:${source.slice(0, offset).split('\n').length} ${what}`
  })
}
const TYPES = 'memory 1\ntype P = (x: u32, y: u32)\ntype S = (ptr: [*]mut u32, xs: []mut u32)\n'

describe('the places a program is taken at its word', () => {
  test('are each read, write, length and cast that nothing checks', async () => {
    const cases: [string, string[]][] = [
      ['func f(p: [*]u32, i: u32) -> u32 => p[i]', [UNCHECKED.index]],
      ['func f(p: [*]mut u32, i: u32) { p[i] = 1 }', [UNCHECKED.index]],
      ['func f(p: [*]mut P, i: u32) { p[i].x += 1 }', [UNCHECKED.index]],
      ['func f(p: [*]mut P, i: u32) -> *mut u32 => &p[i].x', [UNCHECKED.index]],
      ['func f(s: *mut S, i: u32) { s.xs.ptr[i] = 1 }', [UNCHECKED.index]],
      ['func f(p: [*]u32, i: u32) -> u32 { func inner() -> u32 => p[i]\nreturn inner() }', [UNCHECKED.index]],
      ['func f(p: [*]mut u32, n: u32) { p[..n] = 0 }', [UNCHECKED.length]],
      ['func f(p: [*]mut u32, n: u32) -> []u32 => p[0..n]', [UNCHECKED.length]],
      ['func f(p: [*]mut u32, n: u32) -> []u32 => (p, n)', [UNCHECKED.length]],
      ['func f(s: *mut S, n: u32) { s.xs.len = n }', [UNCHECKED.length]],
      ['func f(s: *mut S, p: [*]mut u32) { s.xs.ptr = p }', [UNCHECKED.length]],
      ['func f(s: *mut S) { s.xs.ptr += 1 }', [UNCHECKED.length]],
      ['func f(p: *mut []u32, n: u32) { p.len = n }', [UNCHECKED.length]],
      ['func f(p: [*]u8, i: u32) { assert p[i] == 0 }', [UNCHECKED.index]],
      ['func f(p: [*]u8, i: u32) -> u32 { return 1 when p[i] == 0\nreturn 2 }', [UNCHECKED.index]],
      ['func f(p: [*]?*u8, i: u32) -> u8 { if let q = p[i] { return q.* }\nreturn 2 }', [UNCHECKED.index]],
      ['func f(n: u32) -> *u8 => n as *u8', [UNCHECKED.address]],
      ['func f(g: (u32) -> u32) -> *u32 => g as *u32', [UNCHECKED.address]],
      ['func f(b: bool) -> u32#1 => b as u32#1', [UNCHECKED.range]],
      ['func f(b: bool) -> *u8 => b as *u8', [UNCHECKED.address]],
      ['global g: *i32 = 16 as *i32', [UNCHECKED.address]],
      ['func f(p: *u8) -> *u32 => p as *u32', [UNCHECKED.pointee]],
      ['func f(x: u32) -> u32#4 => x as u32#4', [UNCHECKED.range]],
    ]
    for (const [source, what] of cases) expect([source, await places({ 'main.ents': TYPES + source })]).toEqual([source, what.map((w) => `main.ents:4 ${w}`)])
  })

  test('are none of what is checked, or known when the program is compiled', async () => {
    for (const source of [
      'func f(xs: []u32, i: u32) -> u32 => xs[i] ?? 0',
      'func f(xs: []mut u32, i: u32) { return when i >= xs.len\nxs[i] = 1 }',
      'func f(xs: []u32, n: u32) -> []u32 => xs[..n] ?? &[]',
      'func f(p: *[4]u32, i: u32#4) -> u32 => p[i]',
      'func f(x: u32#3) -> u32#4 => x as u32#4',
      'func f() -> u32#4 => 3 as u32#4',
      'func f(b: bool) -> u32#2 => b as u32#2',
      'func f(x: u8) -> u32#256 => x as u32#256',
      'func f() -> u32#4 => sizeof(u8) as u32#4',
      'func f() -> u128#4 => (3:u32) as u128#4',
      'func f(p: *mut u32) -> *u32 => p as *u32',
      'func f(p: *u8) -> u32 => p as u32',
      'func f() -> (u32, u32) => (1, 2)',
      'func f(comptime T: type, p: [*]T, i: u32) -> T => p[i]     // in no program: nothing calls it',
      'test "t" { let p = 8 as [*]u8\nassert p[0] == 0 }',
    ]) expect([source, await places({ 'main.ents': TYPES + source })]).toEqual([source, []])
  })

  test('are listed once for all the instances of a generic, where it is written', async () => {
    expect(await places({
      'lib.ents': '// a line\nexport func at(comptime T: type, p: [*]T, i: u32) -> T => p[i]',
      'main.ents': `import "./lib.ents" ( "at" func at(comptime T: type, p: [*]T, i: u32) -> T )
export func f(p: [*]u8, q: [*]u32) -> u32 => p.at(1) + q.at(2)`,
    })).toEqual([`lib.ents:2 ${UNCHECKED.index}`])
  })
})
