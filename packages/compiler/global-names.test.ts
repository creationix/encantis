// A global of another module is one variable, under however many names a
// module imports it (reference 7.1): whatever the compiler decides by whether a
// variable changes (what a loop reads again, the order of operands, the bounds
// of a range) is as it is where the program has one name for it.

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import type * as AST from './ast'
import { typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { parse } from './parser'
import { wasmOfWat } from './test-utils'

const pathOf = (name: string) => resolve(`/p/${name}.ents`)

function program(files: [string, string, string[]][]) {
  const modules = new Map(files.map(([name, source, imports]) => {
    const parsed = parse(source)
    expect(parsed.errors.map((e) => `${e.message}\n${source}`)).toEqual([])
    return [pathOf(name), { path: pathOf(name), module: parsed.module as AST.Module, source, imports: imports.map(pathOf) }]
  }))
  const check = typecheckProgram(modules, pathOf('main'), { includeTests: false })
  return { errors: [...check.results].flatMap(([, r]) => r.errors.map((e) => e.message)), wat: () => programToWat(modules as never, check.results, pathOf('main')) }
}

const g = `export global n: u32 = 4
export global s: []u32 = &[1, 2, 3, 4]
export global z: *mut [8]u32 = 4096 as *mut [8]u32
export global w: u128 = 5
export global p: (x: u32, y: u32) = (3, 4)`
// The same global in a module between the two
const h = `import "./g" "n" global theirs: u32
export func bump() { theirs = 1 }
export inline func sum3(a: u32) -> u32 { theirs = 9
return a + a }
export inline func times(a: u32) -> u32 { let t: u32 = 0
for _ in a { theirs = 1
t += 1 }
return t }
export func each(comptime k: () -> (), c: u32) -> u32 { let t: u32 = 0
for _ in theirs { k()
t += c }
return t }`
const fromH = `import "./h" (
  "bump" func bump()
  "sum3" func sum3(a: u32) -> u32
  "times" func times(a: u32) -> u32
  "each" func each(comptime k: () -> (), c: u32) -> u32
)`
const types: Record<string, string> = { n: 'u32', s: '[]u32', z: '*mut [8]u32', w: 'u128', p: '(x: u32, y: u32)' }
const second: Record<string, string> = { n: 'm', s: 's2', z: 'z2', w: 'w2', p: 'p2' }

// The program with both names, and with the second written as the first
function source(body: string, both: boolean): string {
  const imports = Object.entries(types).flatMap(([name, type]) => [name, ...(both ? [second[name]] : [])].map((local) => `import "./g" "${name}" global ${local}: ${type}`))
  const code = `func setm() { m = 1 }
export func go() -> u32 {
${body}
}`
  const once = Object.entries(second).reduce((text, [name, other]) => text.replace(new RegExp(`\\b${other}\\b`, 'g'), name), code)
  return `${imports.join('\n')}\n${fromH}\nexport memory 1\n${both ? code : once}`
}

describe('a global imported under two names is one variable', () => {
  const cases: Record<string, string> = {
    'count loop': 'let t: u32 = 0\nfor _ in n { m = 1\nt += 1 }\nreturn t',
    'count loop, part': 'let t: u32 = 0\nfor i in p.x { p2.x = 1\nt += i + 1 }\nreturn t',
    'count loop, whole': 'let t: u32 = 0\nfor i in p.x { p2 = (1, 1)\nt += i + 1 }\nreturn t',
    'count loop, pattern': 'let t: u32 = 0\nfor i in p.x { (_, p2) = (0, (1, 1))\nt += i + 1 }\nreturn t',
    'slice loop': 'let t: u32 = 0\nfor i, x in s { s2 = &[7:u32]\nt = t * 10 + x + i }\nreturn t',
    'slice loop, length': 'let t: u32 = 0\nfor i in s.len { s2 = &[7:u32]\nt += i + 1 }\nreturn t',
    'slice loop, no index': 'let t: u32 = 0\nfor x in s { s2 = &[7:u32]\nt = t * 10 + x }\nreturn t',
    'array loop': 'z.* = [1; 8]\nlet t: u32 = 0\nfor i, x in z { z2 = 8192 as *mut [8]u32\nt += x + i }\nreturn t',
    'third module': 'let t: u32 = 0\nfor _ in n { bump()\nt += 1 }\nreturn t',
    'inline body': 'let t: u32 = 0\nfor _ in n { t += sum3(1) }\nreturn t',
    'inline argument': 'return sum3(n)',
    'inline loop': 'return times(n)',
    'comptime function': 'return each(setm, 2)',
    'comptime function of the module': 'return each(setm, 1)',
    'min': 'return min(n, if n == 4 { m = 1\n3 } else { 2 })',
    'max': 'return max(n, if n == 4 { m = 9\n3 } else { 2 })',
    'min, wide': 'return min(w, if n == 4 { w2 = 1\n3 } else { 2 }) to u32',
    'abs': 'return abs(n as i32 - (if n == 4 { m = 1\n9 } else { 2 })) as u32',
    'rotate': 'return (n <<< (if n == 4 { m = 1\n3:u32 } else { 2 })) + n',
    'sum': 'return n * (if n == 4 { m = 1\n3:u32 } else { 2 }) + n',
    'tuple': 'let (a, b, c) = (n, if n == 4 { m = 1\n3:u32 } else { 2 }, n)\nreturn a * 100 + b * 10 + c',
    'tuple by name': 'let q: (a: u32, b: u32) = (b: n, a: if n == 4 { m = 1\n3:u32 } else { 2 })\nreturn q.a * 10 + q.b',
    'swap': 'let k = n\n(n, p) = (p2.x, (m, n))\nreturn p.x * 100 + p.y * 10 + m + k',
    'swap whole': 'p = (p2.y, p2.x)\nreturn p.x * 10 + p.y',
    'compound': 'n += if n == 4 { m = 1\n3:u32 } else { 2 }\nreturn n',
    'compound part': 'p.x += if n == 4 { p2.x = 1\n3:u32 } else { 2 }\nreturn p.x',
    'index': 'return s[n - 2] ?? if n == 4 { m = 1\n30:u32 } else { 2 }',
    'index after object': 'return s[if n == 4 { s2 = &[7:u32]\n2:u32 } else { 0 }] ?? 99',
    'index, length': 'return s[if n == 4 { s2 = &[7:u32, 8, 9]\n3:u32 } else { 0 }] ?? 99',
    'if let': 'if let x = s[if n == 4 { s2 = &[7:u32]\n2:u32 } else { 0 }] { return x }\nreturn 99',
    'element through a pointer': 'z.* = [1; 8]\nreturn z[if n == 4 { z2 = 8192 as *mut [8]u32\n2:u32#8 } else { 0 }]',
    'range': 'let r = s[(if n == 4 { s2 = &[7:u32]\n1:u32 } else { 0 })..n] ?? s\nreturn r.len * 10 + (r[0] ?? 0)',
    'range end': 'let r = s[0..(if n == 4 { s2 = &[7:u32]\n3:u32 } else { 0 })] ?? s\nreturn r.len * 10 + (r[0] ?? 0)',
    'range start global': 'let r = s[p.x - 1..(if n == 4 { p2.x = 1\n4:u32 } else { 0 })] ?? s\nreturn r.len * 10 + (r[0] ?? 0)',
    'range loop': 'let t: u32 = 0\nfor i, x in s[1..n] ?? s { m = 1\nt = t * 10 + x + i }\nreturn t',
    'fill': 'z.* = [1; 8]\nz[..4] = if n == 4 { z2 = 8192 as *mut [8]u32\n5:u32 } else { 2 }\nreturn (4096 as *[8]u32)[1]',
    'fill count': 'z.* = [1; 8]\nif let d = z[..n] { d[..] = if n == 4 { m = 1\n5:u32 } else { 2 } }\nreturn z[3]',
    'copy': 'z.* = [1; 8]\nlet far = 8192 as *mut [8]u32\nfar.* = [2; 8]\nz[..4] = (if n == 4 { z2 = 8192 as *mut [8]u32\n(8192 as *[8]u32) } else { z })[..4]\nreturn (4096 as *[8]u32)[1]',
    'store struct': 'z.* = [1; 8]\nz.* = if n == 4 { z2 = 8192 as *mut [8]u32\n[5:u32; 8] } else { [2; 8] }\nreturn (4096 as *[8]u32)[1]',
    'store wide': 'let q = 4096 as *mut u128\nq.* = w + (if n == 4 { w2 = 1\n3:u128 } else { 2 })\nreturn q.* to u32',
    'struct of globals': 'let q = (n, p.x, if n == 4 { p2 = (9, 9)\n1:u32 } else { 2 }, p.x)\nreturn q.1 * 100 + q.2 * 10 + q.3',
    'while': 'let t: u32 = 0\nwhile t < n { m = 2\nt += 1 }\nreturn t',
    'defer': 'defer setm()\nlet t: u32 = 0\nfor _ in n { defer setm()\nt += 1 }\nreturn t * 10 + n',
    'nested function': 'func one() { m = 1 }\nlet t: u32 = 0\nfor _ in n { one()\nt += 1 }\nreturn t',
    'wide in a loop': 'let t: u128 = 0\nfor _ in n { t = t * t + w\nw2 = 1 }\nreturn t to u32',
    'nested loops': 'let t: u32 = 0\nfor _ in n { for _ in m { n = 2\nt += 1 } }\nreturn t',
    'repeat': 'let a = [n; 3]\nm = 1\nreturn a[2]',
    'coalesce': 'return (s[9] ?? n) + (s[8] ?? (if n == 4 { m = 1\n30:u32 } else { 2 })) * n',
    'when': 'let t: u32 = 0\nfor i in n { m = 1\ncontinue when i == 1\nt += i }\nreturn t',
  }
  test('a pattern assigns it by one part', () => {
    const { errors } = program([['g', g, []], ['h', h, ['g']], ['main', source('(n, m) = (1, 2)\nreturn n', true), ['g', 'h']]])
    expect(errors).toEqual(["'m' is assigned by two parts of the pattern: it is the same variable as 'n'"])
  })

  for (const [name, body] of Object.entries(cases)) {
    test(name, async () => {
      const gives = async (both: boolean) => {
        const { errors, wat } = program([['g', g, []], ['h', h, ['g']], ['main', source(body, both), ['g', 'h']]])
        expect(errors).toEqual([])
        const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat()) as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
        return (instance.exports.go as () => number)()
      }
      expect(await gives(true)).toBe(await gives(false))
    })
  }

  test('a count loop runs as many times as the count was', async () => {
    const { wat } = program([['g', g, []], ['h', h, ['g']], ['main', source(cases['count loop'], true), ['g', 'h']]])
    const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat()) as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
    expect((instance.exports.go as () => number)()).toBe(4)
  })

  // The advice of a comparison holds up to the first write of the global
  test('a comparison is forgotten where the other name is assigned', () => {
    const said = (write: string) => program([['g', g, []], ['main', `import "./g" "n" global n: u32
import "./g" "n" global m: u32
data xs = [1:u8, 2, 3, 4]
export func go() -> u8 {
  if n < 4 { ${write}
    return xs[n] }
  return 0
}`, ['g']]]).errors.map((e) => /copy it to a local/.test(e))
    expect(said('')).toEqual([true])
    expect(said('n = 1')).toEqual([false])
    expect(said('m = 1')).toEqual([false])
  })
})
