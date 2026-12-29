// calc.ents is a compiler, so what tests it is what it compiles: each
// expression here is given to it on standard input, and the module it writes
// on standard output is instantiated and called.

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import wabt from 'wabt'

const file = resolve(import.meta.dir, 'calc.ents')

async function build(): Promise<WebAssembly.Module> {
  const load = await loadModule(file)
  if (load.errors.length > 0) throw new Error(load.errors.map((e) => e.message).join('\n'))
  const check = typecheckProgram(load.modules, file, { includeTests: false })
  if (check.errors.length > 0) throw new Error(check.errors.map((e) => e.message).join('\n'))
  const w = await wabt()
  const parsed = w.parseWat('calc.wat', programToWat(load.modules, check.results, file), {
    multi_value: true,
    bulk_memory: true,
  })
  parsed.validate()
  const { buffer } = parsed.toBinary({})
  parsed.destroy()
  return WebAssembly.compile(buffer as BufferSource)
}

const compiler = await build()

class Exit extends Error {
  constructor(readonly code: number) {
    super(`exit ${code}`)
  }
}

// Runs the compiler as a WASI program: `source` is its standard input.
// `broken` is a descriptor whose calls fail once standard input has given
// `source`: 0 for a read that fails, 1 for a standard output that is closed.
function compile(source: string, broken?: 0 | 1): { module: Uint8Array; errors: string; code: number } {
  const input = new TextEncoder().encode(source)
  let read = 0
  const written: [number[], number[]] = [[], []]
  let memory: WebAssembly.Memory
  const instance = new WebAssembly.Instance(compiler, {
    wasi_snapshot_preview1: {
      fd_read(fd: number, iovs: number, count: number, nread: number): number {
        if (fd !== 0) return 8
        const view = new DataView(memory.buffer)
        let total = 0
        for (let i = 0; i < count; i++) {
          const at = view.getUint32(iovs + i * 8, true)
          const n = Math.min(view.getUint32(iovs + i * 8 + 4, true), input.length - read)
          new Uint8Array(memory.buffer, at, n).set(input.subarray(read, read + n))
          read += n
          total += n
        }
        if (broken === 0 && total === 0) return 6
        view.setUint32(nread, total, true)
        return 0
      },
      fd_write(fd: number, iovs: number, count: number, nwritten: number): number {
        if ((fd !== 1 && fd !== 2) || fd === broken) return 8
        const view = new DataView(memory.buffer)
        let total = 0
        for (let i = 0; i < count; i++) {
          const at = view.getUint32(iovs + i * 8, true)
          const n = view.getUint32(iovs + i * 8 + 4, true)
          written[fd - 1].push(...new Uint8Array(memory.buffer, at, n))
          total += n
        }
        view.setUint32(nwritten, total, true)
        return 0
      },
      proc_exit(code: number) {
        throw new Exit(code)
      },
    },
  })
  memory = instance.exports.memory as WebAssembly.Memory
  let code = 0
  try {
    ;(instance.exports._start as () => void)()
  } catch (err) {
    if (!(err instanceof Exit)) throw err
    code = err.code
  }
  return { module: new Uint8Array(written[0]), errors: new TextDecoder().decode(new Uint8Array(written[1])), code }
}

// The function an expression compiles to
function calc(source: string): (...args: bigint[]) => bigint {
  const { module, errors, code } = compile(source)
  expect(errors).toBe('')
  expect(code).toBe(0)
  const instance = new WebAssembly.Instance(new WebAssembly.Module(module as BufferSource))
  return instance.exports.calc as (...args: bigint[]) => bigint
}

describe('what calc.ents compiles runs', () => {
  test('arithmetic', () => {
    expect(calc('1 + 2 * 3')()).toBe(7n)
    expect(calc('(1 + 2) * 3')()).toBe(9n)
    expect(calc('7 - 2 - 1')()).toBe(4n)
    expect(calc('100 / 7 / 2')()).toBe(7n)
    expect(calc('-7 / 2')()).toBe(-3n)
    expect(calc('-7 % 3')()).toBe(-1n)
    expect(calc('- - 5')()).toBe(5n)
    expect(calc('2 * -3')()).toBe(-6n)
    expect(calc(' \t\n42\r\n')()).toBe(42n)
  })

  test('names are parameters, in the order they first appear', () => {
    expect(calc('(a + b) * 2 - a % 7')(3n, 4n)).toBe(11n)
    expect(calc('b - a')(10n, 3n)).toBe(7n)
    expect(calc('x_1 * x_1 + _y')(5n, 1n)).toBe(26n)
    expect(calc('a - - b * (c)')(10n, 3n, 2n)).toBe(16n)
  })

  test('the values are i64s: a sum wraps, and a division by 0 traps', () => {
    const most = 9223372036854775807n
    expect(calc('9223372036854775807')()).toBe(most)
    expect(calc('9223372036854775807 + 1')()).toBe(-most - 1n)
    expect(calc('a * a')(1n << 62n)).toBe(0n)
    expect(() => calc('1 / (a - a)')(5n)).toThrow(WebAssembly.RuntimeError)
    expect(() => calc('a % 0')(5n)).toThrow(WebAssembly.RuntimeError)
    expect(() => calc('(0 - 9223372036854775807 - 1) / -1')()).toThrow(WebAssembly.RuntimeError)
  })

  test('the parameters have their names in the name section', () => {
    const [section] = WebAssembly.Module.customSections(new WebAssembly.Module(compile('width * height').module as BufferSource), 'name')
    expect(new TextDecoder().decode(section)).toBe('\x02\x12\x01\x00\x02\x00\x05width\x01\x06height')
  })

  test('a body of more than 127 bytes has a size of two bytes', () => {
    const terms = Array.from({ length: 100 }, (_, i) => `${i}`)
    expect(calc(terms.join(' + '))()).toBe(4950n)
  })

  test('operands nest 200 deep, and a function has 1000 parameters', () => {
    expect(calc(`${'('.repeat(200)}a${')'.repeat(200)}`)(9n)).toBe(9n)
    expect(calc(`${'-'.repeat(200)}a`)(9n)).toBe(9n)
    const names = Array.from({ length: 1000 }, (_, i) => `n${i}`)
    expect(calc(names.join('+'))(...names.map((_, i) => BigInt(i)))).toBe(499500n)
  })
})

// A random expression over a, b and c, and what it is: a number, or 'trap'
// where wasm's i64.div_s or i64.rem_s traps.
type Value = bigint | 'trap'
const wrap = (n: bigint) => BigInt.asIntN(64, n)
const least = -(1n << 63n)

function random(next: () => number, args: bigint[], depth: number): [source: string, value: Value] {
  const pick = next() % (depth > 4 ? 2 : 6)
  if (pick === 0) {
    const n = BigInt(next() % 1000) * (next() % 4 === 0 ? 1n << 53n : 1n)
    return [`${n}`, n]
  }
  if (pick === 1) {
    const i = next() % args.length
    return ['abc'[i], args[i]]
  }
  if (pick === 2) {
    const [source, value] = random(next, args, depth + 1)
    return [`-${source}`, value === 'trap' ? value : wrap(-value)]
  }
  const [left, a] = random(next, args, depth + 1)
  const [right, b] = random(next, args, depth + 1)
  const op = '+-*/%'[next() % 5]
  const source = `(${left} ${op} ${right})`
  if (a === 'trap' || b === 'trap') return [source, 'trap']
  if (op === '+') return [source, wrap(a + b)]
  if (op === '-') return [source, wrap(a - b)]
  if (op === '*') return [source, wrap(a * b)]
  if (b === 0n) return [source, 'trap']
  if (op === '/') return [source, a === least && b === -1n ? 'trap' : a / b]
  return [source, a % b]
}

test('random expressions give what the same arithmetic gives in 64 bits', () => {
  let seed = 0x2545f491
  const next = () => {
    seed ^= seed << 13
    seed ^= seed >>> 17
    seed ^= seed << 5
    return seed >>> 0
  }
  for (let i = 0; i < 300; i++) {
    const args = [BigInt(next() % 200) - 100n, wrap(BigInt(next()) * BigInt(next())), BigInt(next() % 7)]
    const [source, value] = random(next, args, 0)
    // The function's parameters are the names in the order they first appear
    const given = [...new Set(source.match(/[abc]/g))].map((name) => args['abc'.indexOf(name)])
    const f = calc(source)
    if (value === 'trap') expect(() => f(...given), source).toThrow(WebAssembly.RuntimeError)
    else expect(f(...given), source).toBe(value)
  }
})

describe('what is wrong is reported by line and column', () => {
  const cases: [source: string, errors: string][] = [
    ['(1 + 2', '1:7: expected )\n'],
    ['(1 + 2\n', '1:7: expected )\n'],
    ['1 +', '1:4: expected a number, a name or (\n'],
    ['', '1:1: expected a number, a name or (\n'],
    ['1 2', '1:3: expected an operator\n'],
    ['a\n  + b\n  + $', '3:5: this character is no part of an expression\n'],
    ['a +\n9223372036854775808', '2:1: a number is at most 9223372036854775807\n'],
    [`${'('.repeat(201)}a${')'.repeat(201)}`, '1:202: operands nest 200 deep at most\n'],
    [Array.from({ length: 1001 }, (_, i) => `n${i}`).join('\n+'), '1001:2: a function has 1000 parameters at most\n'],
    [`${'1 + '.repeat(4096)}1`, '1:16385: an expression is shorter than 16 KiB\n'],
  ]
  for (const [source, errors] of cases) {
    test(errors.trim(), () => {
      expect(compile(source)).toEqual({ module: new Uint8Array(0), errors, code: 1 })
    })
  }
})

describe('it never leaves half a module behind an exit code of 0', () => {
  test('standard input that fails after it gave an expression', () => {
    expect(compile('7', 0)).toEqual({ module: new Uint8Array(0), errors: 'standard input could not be read\n', code: 1 })
  })
  test('standard output that is closed', () => {
    expect(compile('7', 1)).toEqual({
      module: new Uint8Array(0),
      errors: 'the module could not be written to standard output\n',
      code: 1,
    })
  })
})
