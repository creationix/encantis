// Optional pointers and slices (reference 2.5): ?*T is an address and a
// flag, !*T one word with 0 for none, ?[]T a slice with 0xFFFFFFFF twice for
// none; placed data (3.2) and slices compared by identity (4.3).
import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { typecheck } from './checker'
import { moduleToWat } from './codegen'
import { runTestsOfSource, watOfSource } from './test-utils'
import { loadModule } from './loader'
import { typecheckProgram } from './checker'
import { mkdtemp, rm, writeFile } from 'fs/promises'
import { tmpdir } from 'os'
import { join } from 'path'

function modWat(code: string): string {
  const parsed = parse(code)
  if (parsed.errors.length > 0 || !parsed.module) throw new Error(`Parse error: ${parsed.errors[0]?.message}`)
  const check = typecheck(parsed.module)
  if (check.errors.length > 0) throw new Error(`Check error: ${check.errors.map((e) => e.message).join('; ')}`)
  return moduleToWat(parsed.module, check)
}

const errorsOf = (code: string) => typecheck(parse(code).module!).errors.map((e) => e.message)

async function run(code: string, imports: WebAssembly.Imports = {}): Promise<Record<string, (...args: number[]) => any>> {
  const { default: wabt } = await import('wabt')
  const wasm = (await wabt()).parseWat('test.wat', modWat(code), { multi_value: true, bulk_memory: true })
  wasm.validate()
  const { buffer } = wasm.toBinary({})
  wasm.destroy()
  const { instance } = await WebAssembly.instantiate(buffer, imports)
  return instance.exports as Record<string, (...args: number[]) => any>
}

describe('a ?*T', () => {
  test('is an address and a flag: it can point at address 0, and a flag other than 0 or 1 traps', async () => {
    const x = await run(`
      type Node = (next: ?*Node, v: u8)
      memory 1
      export func at_zero() -> u32 => if let p = id(0 as *u32) { 1 } else { 0 }
      func id(p: ?*u32) -> ?*u32 => p
      export func store(at: u32, gone: bool) {
        let n = at as *mut Node
        if gone { n.next = none } else { n.next = at as *Node }
        n.v = 9
      }
      export func present(at: u32) -> u32 => if let p = (at as *Node).next { (p as u32) + 1 } else { 0 }
      export func flag(at: u32) -> u8 => ((at + 4) as *u8).*
      export func poke(at: u32, b: u8) {
        let f = (at + 4) as *mut u8
        f.* = b
      }
      export func pass(p: ?*u8) -> u32 => if let q = p { 1 } else { 0 }
    `)
    expect(x.at_zero()).toBe(1)
    x.store(64, 0)
    expect(x.present(64)).toBe(65)
    expect(x.flag(64)).toBe(1)
    x.store(64, 1)
    expect(x.present(64)).toBe(0)
    expect(x.flag(64)).toBe(0)
    x.poke(64, 2)
    expect(() => x.present(64)).toThrow()
    // From the host: the flag is checked where it comes in
    expect(x.pass(0, 1)).toBe(1)
    expect(x.pass(0, 0)).toBe(0)
    expect(() => x.pass(0, 2)).toThrow()
  })

  test('none is written none, and 0 is a number', () => {
    expect(errorsOf('func f() -> ?*u8 => 0\nfunc g(p: ?*u8) -> bool => p == 0\nfunc h() -> u32 => none\nfunc k() { let x = none }')).toEqual([
      'cannot assign int(0) to ?*u8: none is written none, and 0 is a number',
      "'==' cannot be applied to ?*u8 and int(0): none is written none, as in x == none",
      'cannot assign none to u32: only an optional (?*T, !*T, ?[]T) has a none',
      'none takes its type from where it is used: give it one, as in let p: ?*u8 = none',
    ])
    expect(errorsOf('func f(p: *mut u8) -> ?*u8 => p\nfunc g(s: []mut u8) -> ?[]u8 => s\nfunc h(p: ?*u8) -> ?*u8 => if p == none { none } else { p }')).toEqual([])
  })
})

describe('a !*T', () => {
  test('nullable() traps on the address 0, and costs nothing for data', async () => {
    const code = `
      data seven = 7:u32
      export func make(n: u32) -> u32 => if let p = nullable(n as *u32) { 1 } else { 0 }
      export func back(p: ?*u32) -> u32 => if let q = nullable(p) { 1 } else { 0 }
      export func known() -> u32 => if let p = nullable(seven) { p.* } else { 0 }
      export func widen(p: !*u32) -> ?*u32 => p
    `
    const x = await run(code)
    expect(x.make(8)).toBe(1)
    expect(() => x.make(0)).toThrow()
    expect(x.back(0, 0)).toBe(0)
    expect(x.back(8, 1)).toBe(1)
    expect(() => x.back(0, 1)).toThrow()
    expect(x.known()).toBe(7)
    expect(x.widen(0)).toEqual([0, 0])
    expect(x.widen(8)).toEqual([8, 1])
    const wat = watOfSource(code)
    const known = wat.slice(wat.indexOf('(func $known'), wat.indexOf('(func $widen'))
    expect(known).toContain('i32.load')
    expect(known).not.toContain('unreachable')
  })

  test('is made only by nullable()', () => {
    expect(errorsOf('func f(p: *u32) -> !*u32 => p\nfunc g(n: u32) -> !*u32 => n as !*u32')).toEqual([
      'cannot assign *u32 to !*u32',
      'cannot cast u32 to !*u32: write nullable(p), which traps where the address is 0',
    ])
  })
})

describe('a ?[]T', () => {
  test('is none where both words are 0xFFFFFFFF, and (0, 0) is an empty slice', async () => {
    const x = await run(`
      export func none_words() -> ?[]u8 => none
      export func empty() -> ?[]u8 => (0 as [*]u8, 0)
      export func is_none(s: ?[]u8) -> bool => s == none
      export func named() -> (s: ?[]u8, t: []u8) { }
    `)
    expect(x.none_words()).toEqual([-1, -1])
    expect(x.empty()).toEqual([0, 0])
    expect(x.is_none(-1, -1)).toBe(1)
    expect(x.is_none(0, 0)).toBe(0)
    expect(x.is_none(-1, 0)).toBe(0)
    expect(x.named()).toEqual([-1, -1, 0, 0])
  })
})

describe('slices', () => {
  test('compare by address and length', async () => {
    const x = await run('export func eq(a: []u8, b: []u8) -> bool => a == b\nexport func ne(a: []u8, b: []u8) -> bool => a != b')
    expect(x.eq(8, 3, 8, 3)).toBe(1)
    expect(x.eq(8, 3, 8, 2)).toBe(0)
    expect(x.eq(8, 3, 11, 3)).toBe(0)
    expect(x.ne(8, 3, 11, 3)).toBe(1)
  })

  test('of a type with no size are refused', () => {
    expect(errorsOf('func a(s: []()) -> u32 => s.len\nfunc b(p: *[4][0]u8) -> u32 => 1')).toEqual([
      '[]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own',
      '*[4][0]u8 is a sequence in memory of [0]u8, which has no size: its elements would have no addresses of their own',
    ])
  })
})

describe('placed data', () => {
  test('is at its address, and an entry of zeros adds no segment', () => {
    const wat = modWat(`
      data screen @ 0x10000 = mut [0:u8; 64]
      data low: *mut u32 @ 0 = mut 7:u32
      data hi = "hi"
      export func f() -> u32 => (screen as u32) + low.* + hi[0] as u32
    `)
    expect(wat).toContain('(memory 2)')
    expect(wat).toContain('(data (i32.const 0) "\\07")')
    expect(wat).toContain('(data (i32.const 8) "hi")')
    expect(wat).not.toContain('(data (i32.const 65536)')
  })

  test('is checked for fit, alignment and overlap', () => {
    expect(errorsOf('data a @ 3 = [1:u32]\ndata b @ 0x200 = [1:u32, 2]\ndata c @ 0x204 = [5:u8]\ndata d @ 0xFFFFFFFE = [1:u32]')).toEqual([
      'cannot place a at 3: a u32 is aligned to 4 bytes',
      'cannot place c at 516: it overlaps b, at 512 to 520',
      'cannot place d at 4294967294: its 4 bytes do not fit in a 4 GiB memory',
    ])
  })

  test('a table is its row pointers, a framed repeat its elements and end, and an empty entry takes no bytes', async () => {
    expect(errorsOf('data t: *[2][2]u8 @ 16 = [[1, 2], [3, 4]]\ndata u @ 20 = [9:u32]')).toEqual([
      'cannot place u at 20: it overlaps t, at 16 to 24',
    ])
    expect(errorsOf('data z: *[!]u8 @ 64 = [2:u8; 4]\ndata w @ 68 = [1:u8]')).toEqual([
      'cannot place w at 68: it overlaps z, at 64 to 69',
    ])
    const x = await run('data a @ 8 = [1:u32]\ndata e: *[0]u8 @ 9 = []\nexport func f() -> u32 => a[0] + e.len')
    expect(x.f()).toBe(1)
  })
})

describe('found in review', () => {
  test('a ?*[N]T made a ?[]T is tested for none, and has the length N', async () => {
    const x = await run('export func f(p: ?*[3]u8) -> ?[]u8 => p\nexport func g(p: !*[3]u8) -> ?[]u8 => p')
    expect(x.f(8, 1)).toEqual([8, 3])
    expect(x.f(0, 0)).toEqual([-1, -1])
    expect(x.g(8)).toEqual([8, 3])
    expect(x.g(0)).toEqual([-1, -1])
  })

  test('no slice of nullable pointers is a slice of optional slices', () => {
    expect(errorsOf('func f(p: []!*[3]u8) -> []?[]u8 => p')).toEqual(['cannot assign []!*[3]u8 to []?[]u8'])
  })

  test('a !*[N]T is resolved before a range copies from it', () => {
    expect(errorsOf('data d = mut [0:u8; 4]\nfunc f(s: !*[4]u8) { d[0..4] = s }')).toEqual([
      'the source may be none: resolve it with ?? or if let first',
    ])
  })

  test('a ?*T in the payload of an enum from the host is checked where its variant is the one given', async () => {
    const x = await run('enum E { A(?*u8), B(u32, u32) }\nexport func f(e: E) -> u32 => if let A(p) = e { if p == none { 0 } else { 1 } } else { 2 }')
    expect(x.f(0, 8, 1)).toBe(1)
    expect(x.f(0, 8, 0)).toBe(0)
    expect(() => x.f(0, 8, 2)).toThrow()
    expect(x.f(1, 8, 2)).toBe(2)
  })

  test('a literal laid out for a ?*T is present, and data is never none', async () => {
    const x = await run('export func f() -> ?*[2]u8 => &[1:u8, 2]\nexport func g() -> ?[*]u8 => "ab"\nexport func h() -> u8 => (f() ?? &[0:u8, 0])[1]')
    expect(x.f()[1]).toBe(1)
    expect(x.g()[1]).toBe(1)
    expect(x.h()).toBe(2)
    expect(errorsOf('data x: ?*u8 @ 0 = 7:u8\ndata y: !*[2]u8 = [1, 2]')).toEqual(['data is never none: write `*u8`', 'data is never none: write `*[2]u8`'])
  })

  test('a ?*T is two registers of the thousand a function has', () => {
    expect(errorsOf('export func f(p: [501]?*u8) -> u32 => 1').length).toBe(1)
  })

  test('a ?*T in an enum in an enum from the host is checked', async () => {
    const x = await run('enum E { A(?*u8), B }\nenum F { C(E), D }\nexport func f(v: F) -> u32 => 1')
    expect(x.f(0, 0, 8, 1)).toBe(1)
    expect(() => x.f(0, 0, 8, 2)).toThrow()
    expect(x.f(1, 0, 8, 2)).toBe(1)
    expect(x.f(0, 1, 8, 2)).toBe(1)
  })

  test('placed framed tables, length-prefixed arrays and empty entries', () => {
    expect(errorsOf('data t: *[!][2]u8 @ 16 = [[1, 2], [3, 4]]\ndata u @ 24 = [9:u32]')).toEqual(['cannot place u at 24: it overlaps t, at 16 to 28'])
    expect(errorsOf('data a: *[?]u8 @ 16 = [1, 2]\ndata b @ 18 = [3:u8]')).toEqual(['cannot place b at 18: it overlaps a, at 16 to 19'])
    expect(modWat('data e: *[0]u8 @ 0xFFFFFFFF = []\nexport func f() -> u32 => e.len')).not.toContain('65536')
  })

  test('&a[i] given for a ?*T keeps its index check', async () => {
    const x = await run('data a = [1:u8, 2]\nfunc f(i: u32) -> ?*u8 => &a[i]\nexport func g(i: u32) -> u32 => if let p = f(i) { p.* as u32 } else { 9 }')
    expect([x.g(1), x.g(2)]).toEqual([2, 9])
  })

  test('an enum in an enum whose slots are wider is checked in those widths', async () => {
    const x = await run('enum E { A(?*u8), B }\nenum F { C(E), D(u64, u64, u64) }\nexport func f(v: F) -> u32 => 1')
    expect(x.f(0, 0n, 8n, 1n)).toBe(1)
    expect(() => x.f(0, 0n, 8n, 2n)).toThrow()
    expect(x.f(1, 0n, 8n, 2n)).toBe(1)
  })

  test('the left of == on two slices is read before the right runs', async () => {
    const x = await run(`
      data text = "abcd"
      global s: []u8 = ""
      func swap() -> []u8 {
        s = text[0..1] ?? ""
        return s
      }
      export func f() -> bool {
        s = text[0..2] ?? ""
        return s == swap()
      }
    `)
    expect(x.f()).toBe(0)
  })

  test('a mut literal for a ?*T is present, a none alone is data, and a placed string\'s prefix counts its elements', async () => {
    const x = await run('export func f() -> ?*u8 => mut 3:u8\ndata s: *?[]u8 @ 16 = none\nexport func g() -> bool => s.* == none')
    expect(x.f()[1]).toBe(1)
    // 128 bytes are 64 u16s: a prefix of one byte
    expect(errorsOf(`data a: *[?]u16 @ 8 = "${'a'.repeat(128)}"\ndata b @ 136 = [1:u8]`)).toEqual(['cannot place b at 136: it overlaps a, at 8 to 137'])
    // 256 bytes are 128 u16s: a prefix of two
    expect(errorsOf(`data a: *[?]u16 @ 8 = "${'a'.repeat(256)}"\ndata b @ 265 = [1:u8]`)).toEqual(['cannot place b at 265: it overlaps a, at 8 to 266'])
  })

  test('a ?*T field of a mut literal, and globals of a cast none', async () => {
    const x = await run('type T = (p: ?*[2]u8)\nfunc m(x: u8) -> *mut T => mut T(mut [x, 2])\nexport func f(x: u8) -> u8 => (m(x).p ?? &[0:u8, 0])[0]\nglobal p: ?*u8 = none as !*u8\nglobal s: ?[]u8 = none as ?*[2]u8\nexport func g() -> bool => p == none && s == none')
    expect(x.f(7)).toBe(7)
  })

  test('an unnamed ?*T parameter of an export is checked', async () => {
    const x = await run('export func f(?*u8) -> u32 => 1')
    expect(x.f(0, 1)).toBe(1)
    expect(() => x.f(0, 2)).toThrow()
  })

  test('an optional is compared with no bare literal, a !*T casts to no number, and a literal is no !*T', () => {
    expect(errorsOf('func f(s: ?*[3]u8) -> bool => s == [1:u8, 2, 3]')).toEqual(["'==' cannot be applied to ?*[3]u8 and [3]u8"])
    expect(errorsOf('func f(p: !*u8) -> u32 => p as u32')).toEqual(["cannot cast !*u8 to u32: it may be none — resolve it with 'if let' or '??' first"])
    expect(errorsOf('func f() -> !*[2]u8 => &[1, 2]\nfunc g() -> !*u8 => mut 1:u8')).toEqual([
      'cannot assign *[2]u8 to !*[2]u8: write nullable(p), which traps where the address is 0',
      'cannot assign *u8 to !*u8: write nullable(p), which traps where the address is 0',
    ])
  })

  test('a named ?[]T result that is a parameter starts as the parameter, a cast none in a struct global is constant, and a u128 is aligned to 16', async () => {
    const x = await run('export func f(s: ?[]u8) -> (s: ?[]u8) { }\nglobal g: (p: ?*u8, x: u8) = (none as !*u8, 1)\nexport func h() -> bool => g.p == none && g.x == 1')
    expect(x.f(8, 2)).toEqual([8, 2])
    expect(x.h()).toBe(1)
    expect(errorsOf('data a @ 8 = 0:u128')).toEqual(['cannot place a at 8: a u128 is aligned to 16 bytes'])
  })

  test('an annotated none alone is data, and only an empty range at 2^32 starts at 0xFFFFFFFF', async () => {
    const x = await run('data s: *?[]u8 = none:?[]u8\nexport func g() -> bool => s.* == none\nexport func r(p: [*]u8, a: u32, b: u32) -> []u8 => p[a..b]')
    expect(x.r(-1, 1, 2)).toEqual([0, 1])
    expect(x.r(-1, 1, 1)).toEqual([-1, 0])
    expect(x.r(8, 0, 0)).toEqual([8, 0])
  })

  test('a string given for a ?*u8 in a table is laid out apart, and a placed literal is sized with what it spreads', async () => {
    const x = await run('data a: *[2]?*u8 = ["a", "b"]\nexport func f() -> u32 => if let p = a[1] { p.* } else { 0 }')
    expect(x.f()).toBe(98)
    expect(errorsOf('data a: *[!]u8 @ 8 = ["abc", "de"]\ndata b @ 13 = 9:u8\ndata c: []u8 @ 16 = ["abc"; 2]\ndata d @ 21 = 9:u8')).toEqual([
      'cannot place b at 13: it overlaps a, at 8 to 14',
      'cannot place d at 21: it overlaps c, at 16 to 22',
    ])
  })

  test('a ?*T from the host that is none equals any none, whatever its address word holds', async () => {
    const g = (v: number) => new WebAssembly.Global({ value: 'i32', mutable: false }, v)
    const code = 'import "env" (\n  "p" global p: ?*u8\n)\nexport func f(a: *u8, some: bool) -> bool { let q: ?*u8 = if some { a } else { none }\n return p == q }'
    const none = await run(code, { env: { p_ptr: g(123), p_some: g(0) } })
    expect(none.f(0, 0)).toBe(1)
    expect(none.f(123, 1)).toBe(0)
    const present = await run(code, { env: { p_ptr: g(123), p_some: g(1) } })
    expect(present.f(123, 1)).toBe(1)
    expect(present.f(124, 1)).toBe(0)
    expect(present.f(0, 0)).toBe(0)
  })

  test('a []!*T element is read as one word, none where it is 0', () => {
    const wat = modWat('export func f(s: []!*u8, i: u32) -> u8 => if let p = s[i] { p.* } else { 7 }')
    expect(wat).toContain('(local.tee $__tmp_0 (i32.load (i32.add (local.get $s_ptr) (i32.mul (local.get $i) (i32.const 4))))) (i32.ne (local.get $__tmp_0) (i32.const 0))')
    expect(wat).not.toContain('(i32.const 5)')
  })

  test('the test host gives an imported ?[]T global none, and a []T one empty', async () => {
    expect(await runTestsOfSource('import "env" (\n  "s" global s: ?[]u8\n  "e" global e: []u8\n)\ntest "none" {\n  assert s == none\n  assert e.len == 0\n}\n')).toEqual({ ran: ['none'], failed: [] })
  })

  test('a literal laid out for a !*T among the elements of data is refused, a repeat\'s too', () => {
    const refused = 'cannot assign [*]u8 to ![*]u8: write nullable(p), which traps where the address is 0'
    expect(errorsOf('data a: *[2]![*]u8 = ["a", "b"]\ndata b: *[2]![*]u8 = ["a"; 2]')).toEqual([refused, refused, refused])
  })

  test('an inferred sequence in memory of what has no size is refused', () => {
    expect(errorsOf('data a = [(), ()]\ndata z = [[0:u8; 0]; 2]\nfunc f() -> u32 {\n  let p = &[(), ()]\n  let v = [(), ()]\n  return 0\n}')).toEqual([
      '[2]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own',
      '[2][0]u8 is a sequence in memory of [0]u8, which has no size: its elements would have no addresses of their own',
      '[2]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own',
    ])
  })

  test('placed data overlapping another module\'s is refused', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-placed-'))
    try {
      await writeFile(join(dir, 'lib.ents'), 'data a @ 16 = 1:u32\nexport func get() -> u32 => a.*\n')
      await writeFile(join(dir, 'main.ents'), 'import "./lib" "get" func get() -> u32\ndata b @ 18 = 2:u8\ndata c @ 20 = 3:u8\nexport func f() -> u32 => get() + b.* + c.*\n')
      const path = join(dir, 'main.ents')
      const load = await loadModule(path)
      const check = typecheckProgram(load.modules, path)
      expect(check.errors.map((e) => e.message)).toEqual(['cannot place b at 18: it overlaps a, at 16 to 20, in lib.ents'])
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  })

  test('a placed table of ?*u8 given strings is its 5-byte slots, and a host call with no ?*T takes no scratch locals', () => {
    expect(errorsOf('data a: *[2]?*u8 @ 16 = ["a", "b"]\ndata b @ 20 = 9:u8')).toEqual(['cannot place b at 20: it overlaps a, at 16 to 26'])
    expect(modWat('import "env" "n" func n() -> u32\nexport func f() -> u32 => n() + n()')).not.toContain('local')
  })

  test('a plain pointer among ?*Ts gains its flag wherever it stands, and data annotated optional is refused', async () => {
    const x = await run('export func f(p: ?*u8, q: *u8, r: !*u8) -> u32 {\n  let a = [p, q, r]\n  return (if a[0] == none { 1 } else { 0 }) + (if a[1] != none { 2 } else { 0 }) + (if a[2] == none { 4 } else { 0 })\n}')
    expect(x.f(0, 0, 9, 0)).toBe(7)
    expect(errorsOf('data a = [1:u8, 2]:?*[2]u8')).toEqual(['data is never none: write `*[2]u8`'])
  })

  test('a constant optional pointer converted in a global initializer is folded', async () => {
    const x = await run('global x: ?[]u8 = (8 as *[4]u8) as ?*[4]u8\nexport func f() -> u32 => if let s = x { s.len } else { 0 }')
    expect(x.f()).toBe(4)
  })

  test('placed data of elements with no size is refused, not a crash', () => {
    expect(errorsOf('data x: []() @ 0 = [(), ()]')[0]).toBe('[]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own')
  })

  test('none has no address', () => {
    expect(errorsOf('export func f() -> *?*u8 => &none')).toEqual(['none has no address: & takes a literal laid out in memory, a value in memory or an element'])
  })

  test('(none) is none, and a sequence of a type declared further down with no size is refused', async () => {
    const x = await run('export func f(p: ?*u8) -> bool => p == (none)')
    expect(x.f(0, 0)).toBe(1)
    expect(errorsOf('type P = *A\ntype A = [2][0]u8')).toEqual([
      '*A is a sequence in memory of [0]u8, which has no size: its elements would have no addresses of their own',
    ])
    expect(errorsOf('type P = []Z\ntype Z = ()')).toEqual([
      '[]Z is a sequence in memory of Z, which has no size: its elements would have no addresses of their own',
    ])
  })
})

// #412: a [?]T's prefix counts the elements as laid out, a string among
// bytes being its bytes, not the elements written.
describe('a length prefix', () => {
  // The bytes after a prefix under 128, read through a many-pointer
  const items = 'func items(p: *[?]u8) -> []u8 {\n  let at = p as [*]u8\n  return at[1..1 + at[0] as u32]\n}\n'
  const sum = 'func sum(s: []u8) -> u32 {\n  let n: u32 = 0\n  for x in s { n += x as u32 }\n  return n\n}\n'

  test('counts the bytes of strings among bytes, repeated or not, in data and in code', async () => {
    const x = await run(`${items}${sum}
      data a: *[?]u8 = ["abc", "de"]
      data b: *[?]u8 = ["-="; 3]
      data c: *[?]u8 = [1, "ab", (3)]
      data d: *[?]u8 = ["ab", ""]
      export func lens() -> u32 => items(a).len * 1000 + items(b).len * 100 + items(c).len * 10 + items(d).len
      export func sums() -> u32 => sum(items(a)) * 10000 + sum(items(c))
      export func local() -> u32 {
        let p: *[?]u8 = &["ab", "c"]
        return items(p).len
      }
    `)
    expect([x.lens(), x.local()]).toEqual([5642, 3])
    expect(x.sums()).toBe((97 + 98 + 99 + 100 + 101) * 10000 + 1 + 97 + 98 + 3)
  })

  test('a long one takes two bytes, and placed data after it is checked for overlap', async () => {
    const long = 'x'.repeat(100)
    const x = await run(`data a: *[?]u8 @ 16 = ["${long}", "${long}"]\nexport func f() -> u32 => (a as [*]u8)[0] as u32 + ((a as [*]u8)[1] as u32 << 8)`)
    // 200 in LEB128 is 0xC8 0x01
    expect(x.f()).toBe(0xC8 + (0x01 << 8))
    expect(errorsOf(`data a: *[?]u8 @ 16 = ["${long}", "${long}"]\ndata b @ 217 = [1:u8]`)).toEqual(['cannot place b at 217: it overlaps a, at 16 to 218'])
    expect(errorsOf(`data a: *[?]u8 @ 16 = ["ab"; 3]\ndata b @ 23 = [1:u8]`)).toEqual([])
    expect(errorsOf(`data a: *[?]u8 @ 16 = ["ab"; 3]\ndata b @ 22 = [1:u8]`)).toEqual(['cannot place b at 22: it overlaps a, at 16 to 23'])
  })

  test('a slice laid out in a struct counts the bytes of its strings too', async () => {
    const x = await run(`
      type S = (s: []u8)
      data v: *S = (s: mut ["ab", "c"])
      data w: *S = (s: ["ab"; 2])
      data t: *[2][]u8 = [["ab", "c"], ["d"; 2]]
      export func f() -> u32 => v.s.len * 1000 + w.s.len * 100 + t[0].len * 10 + t[1].len
    `)
    expect(x.f()).toBe(3432)
  })

  test('a string for wider framed elements is a whole number of them', () => {
    expect(errorsOf('data a: *[?]u16 = "abc"')).toEqual(['cannot assign a string of 3 bytes to *[?]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[!]u32 = "abcde"')).toEqual(['cannot assign a string of 5 bytes to *[!]u32: it is no whole number of u32 elements'])
    expect(modWat('data a: *[?]u16 = "abcd"\nexport func f() -> u32 => a as u32')).toContain('"\\02abcd"')
    // also in a repeat, a row and for elements that are no numbers
    const among = 'cannot use a string literal among u16 elements — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])'
    expect(errorsOf('data a: *[?]u16 = ["abc"; 1]')).toEqual([among])
    expect(errorsOf('data a: *[1]u16 = ["ab"; 1]')).toEqual([among])
    expect(errorsOf('data a: *[2]*[?]u16 = ["abc", "ab"]')).toEqual(['cannot assign a string of 3 bytes to *[?]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[?]*u8 = "abc"')).toEqual(['cannot assign a string literal to *[?]*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal'])
    expect(errorsOf('data a: *[?](u8, u8) = "abc"')).toEqual(['cannot assign a string of 3 bytes to *[?](u8, u8): it is no whole number of (u8, u8) elements'])
  })

  test('a string is no bytes for elements that are structs or addresses', () => {
    const among = (t: string) => `cannot use a string literal among ${t} elements — a string is bytes ([]u8); write the ${t} elements as an array literal`
    expect(errorsOf('data a: *[?](u8, u8) = ["abc"; 1]')).toEqual([among('(u8, u8)')])
    expect(errorsOf('data a: *[1](u8, u8) = ["ab"]')).toEqual([among('(u8, u8)')])
    expect(errorsOf('data a: [](a: u8) = ["ab"]')).toEqual([among('(a: u8)')])
    const whole = (t: string, e: string) => `cannot assign a string literal to ${t} — a string is bytes ([]u8); write the ${e} elements as an array literal`
    expect(errorsOf('data a: *[?][]u8 = "abcdefgh"')).toEqual([whole('*[?][]u8', '[]u8')])
    expect(errorsOf('data a: *[1][]u8 = "abcdefgh"')).toEqual([whole('*[1][]u8', '[]u8')])
    expect(errorsOf('data a: *[1]*u8 = "abcd"')).toEqual([whole('*[1]*u8', '*u8')])
    expect(errorsOf('data a: *[?][2]u8 = "ab"')).toEqual([whole('*[?][2]u8', '[2]u8')])
  })

  test('a value known at run time is stored after the prefix and the strings before it', async () => {
    const long = 'a'.repeat(127)
    const x = await run(`${items}
      export func f(x: u8) -> u32 {
        let s = items(&["abc", x, "d"])
        return s.len * 1000 + (s[3] ?? 0) as u32 * 10 + (s[4] ?? 0) - 'd' as u32
      }
      export func g(x: u8) -> u32 {
        let p: *[5]u8 = &["abc", x, "d"]
        let s: []u8 = &["ab", x]
        return p[3] as u32 * 1000 + (s[2] ?? 0) as u32 * 10 + s.len
      }
      export func h(x: u16) -> u32 {
        let p: *[?]u16 = &[1, x]
        let at = p as [*]u8
        return at[0] as u32 * 1000 + at[3] as u32
      }
      export func k(x: u8) -> u32 {
        let p: *[?]u8 = &["${long}", x]
        let at = p as [*]u8
        return at[0] as u32 * 100000 + at[1] as u32 * 1000 + at[129] as u32
      }
    `)
    expect([x.f(9), x.g(9), x.h(9), x.k(9)]).toEqual([5090, 9093, 2009, 12801009])
  })

  test('a value known at run time in an array spread among bytes is stored where it is laid out', async () => {
    const x = await run(`
      export func f(x: u8) -> u32 {
        let s: []u8 = &["", [1, 2], x]
        return s.len * 1000 + (s[1] ?? 0) as u32 * 10 + (s[2] ?? 0) as u32
      }
      export func g(x: u8) -> u32 {
        let s: []u8 = &[[1, x], 3]
        return s.len * 1000 + (s[1] ?? 0) as u32 * 10 + (s[2] ?? 0) as u32
      }
      export func k(x: u8) -> u32 {
        let s: []u8 = &[[1, x]; 2]
        return s.len * 1000 + (s[1] ?? 0) as u32 * 10 + (s[3] ?? 0) as u32
      }
      export func m(x: u8) -> u32 {
        let s: []u8 = &["ab", [x; 2], "c", x]
        return s.len * 1000 + (s[3] ?? 0) as u32 * 10 + (s[5] ?? 0) as u32
      }
      export func big() -> u32 {
        let p: *[?]u8 = &[0; 100000]
        return (p as [*]u8)[0] as u32
      }
    `)
    expect([x.f(9), x.g(9), x.k(9), x.m(9), x.big()]).toEqual([3029, 3093, 4099, 6099, 0xA0])
  })

  test('a framed row given a string is a whole number of its elements', () => {
    expect(errorsOf('data a: *[2][?]u16 = ["abc", "de"]')).toEqual(['cannot assign a string of 3 bytes to [?]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[2]*[!]u16 = ["abc", "de"]')).toEqual(['cannot assign a string of 3 bytes to *[!]u16: it is no whole number of u16 elements'])
    const among = 'cannot use a string literal among u16 elements — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])'
    expect(errorsOf('data a: *[2][?]u16 = [["abc"], ["de"]]')).toEqual([among, among])
    expect(errorsOf('data p: [*][2]u8 = "ab"')).toEqual(['cannot assign a string literal to [*][2]u8 — a string is bytes ([]u8); write the [2]u8 elements as an array literal'])
    expect(errorsOf('data r: *[2][2]u8 = [["a", "b"], ["cd"]]')).toEqual([])
    expect(errorsOf('data a: [][]*[4]u8 = [[["ab"; 2]]]\ndata b: *[4]u8 = ["ab"; 2]')).toEqual([])
    expect(errorsOf('data a: *[4]u8 = ["ab"; 3]')).toEqual(['cannot assign 6 elements to *[4]u8'])
    expect(errorsOf('data a: *[4]u8#16 = ["ab"; 2]').length).toBeGreaterThan(0)
    expect(errorsOf('data a: *[4]u8#16 = [("ab"); 2]').length).toBeGreaterThan(0)
    expect(errorsOf('export func g(x: u8) -> u32 {\n  let p: *[4]u8 = &[[x; 2]; 4]\n  return p[0] as u32\n}')).toEqual(['cannot assign [2]u8 to u8'])
    expect(errorsOf('func f() -> [?]u16 => "abc"')).toEqual(['cannot assign a string of 3 bytes to [?]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data p: [][]*[?]u16 = [["abc"]]')).toEqual(['cannot assign a string of 3 bytes to *[?]u16: it is no whole number of u16 elements'])
  })

  test('annotations hide no array or string from the checks', () => {
    expect(errorsOf('export func f(x: u8) -> *[4]u8 => &[[x, 2]:[2]u8; 4]')).toEqual(['cannot assign [2]u8 to u8'])
    expect(errorsOf('export func f() -> *[4]u8#16 => &["ab":*[2]u8; 2]')).toEqual(['byte 0 value 0x61 exceeds u8#16 range'])
    expect(errorsOf('data a: []u8#16 = [["abc"; 2]; 2]')).toEqual(['byte 0 value 0x61 exceeds u8#16 range'])
  })

  test('a value in an array spread among wider numbers is widened to them', async () => {
    const x = await run('export func f(x: i32) -> i64 {\n  let s: []i64 = &[[1, x], 3]\n  return s[1] ?? 0\n}\nexport func g(x: u8) -> i64 {\n  let s: []i64 = &[[2:i32, x], 3]\n  return s[1] ?? 0\n}')
    expect([x.f(-5), x.g(200)]).toEqual([-5n, 200n])
    // and is not narrowed, as among the elements of the literal itself
    expect(errorsOf('export func f(x: f64) -> u32 {\n  let s: []u8 = &[[1, x], 3]\n  return s.len\n}')).toEqual(['cannot assign f64 to u8'])
  })

  test('a repeat of a constant array among bytes stores nothing, however long', () => {
    const wat = modWat('export func f() -> u32 {\n  let s: []u8 = &[[0]; 1000000]\n  return s.len\n}')
    expect(wat).not.toContain('i32.store8')
    expect(modWat('export func f(x: u8) -> u32 {\n  let s: []u8 = &[[x; 0]; 1000000]\n  return s.len\n}')).not.toContain('i32.store8')
  })

  test('counts wide numbers by their own width, and ends a *[!]T of them with a whole one', async () => {
    // ten u128s are 160 bytes: a prefix of one byte, 10
    const x = await run('data a: *[?]u128 @ 16 = [7; 10]\ndata z: *[!]u128 = [1, 2]\nexport func f() -> u32 => (a as [*]u8)[0] as u32 * 1000 + (a as [*]u8)[1] as u32\nexport func g() -> u32 => z as u32')
    expect(x.f()).toBe(10007)
    expect(errorsOf('data a: *[?]u128 @ 16 = [7; 10]\ndata b @ 176 = [1:u8]')).toEqual(['cannot place b at 176: it overlaps a, at 16 to 177'])
    expect(errorsOf('data a: *[?]u128 @ 16 = [7; 10]\ndata b @ 177 = [1:u8]')).toEqual([])
    expect(modWat('data a: *[?]u128 = [1, 2]\nexport func f() -> u32 => a as u32')).toContain('"\\02\\01')
    // the terminator of a *[!]u128 is 16 zero bytes: what follows starts after it
    expect(errorsOf('data z: *[!]u128 @ 16 = [1, 2]\ndata b @ 63 = [1:u8]')).toEqual(['cannot place b at 63: it overlaps z, at 16 to 64'])
  })
})
