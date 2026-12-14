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
    expect(() => x.is_none(-1, 0)).toThrow()     // present: 0xFFFFFFFF is past the end of memory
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

  test('nested rows are their elements, a table its row pointers, a framed repeat its elements and end, and an empty entry takes no bytes', async () => {
    expect(errorsOf('data t: *[2][2]u8 @ 16 = [[1, 2], [3, 4]]\ndata u @ 18 = [9:u8]')).toEqual([
      'cannot place u at 18: it overlaps t, at 16 to 20',
    ])
    expect(errorsOf('data t: *[2]*[2]u8 @ 16 = [[1, 2], [3, 4]]\ndata u @ 20 = [9:u32]')).toEqual([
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

  test('placed terminated tables, counted arrays and empty entries', () => {
    expect(errorsOf('data t: *[!]*[2]u8 @ 16 = [[1, 2], [3, 4]]\ndata u @ 24 = [9:u32]')).toEqual(['cannot place u at 24: it overlaps t, at 16 to 28'])
    expect(errorsOf('data a: *[#]u8 @ 16 = [1, 2]\ndata b @ 17 = [3:u8]')).toEqual(['cannot place b at 17: it overlaps a, at 12 to 18'])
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

  test('a mut literal for a ?*T is present, a none alone is data, and a placed string counts its count before it', async () => {
    const x = await run('data three = mut 3:u8\nexport func f() -> ?*u8 => three\ndata s: *?[]u8 @ 16 = none\nexport func g() -> bool => s.* == none')
    expect(x.f()[1]).toBe(1)
    const long = 'a'.repeat(128)
    expect(errorsOf(`data a: *[#]u16 @ 16 = "${long}"\ndata b @ 143 = [1:u8]`)).toEqual(['cannot place b at 143: it overlaps a, at 12 to 144'])
  })

  test('a ?*T field of a mut literal, and globals of a cast none', async () => {
    const x = await run('type T = (p: ?*[2]u8)\nfunc m(x: u8) -> *T => &T(&[x, 2])\nexport func f(x: u8) -> u8 => (m(x).p ?? &[0:u8, 0])[0]\nglobal p: ?*u8 = none as !*u8\nglobal s: ?[]u8 = none as ?*[2]u8\nexport func g() -> bool => p == none && s == none')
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
    expect(errorsOf('func f() -> !*[2]u8 => &[1, 2]\nfunc g() -> !*u8 => &1:u8')).toEqual([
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

// Found in review of the pointer model (#394, PR 4)
describe('the pointer model, found in review', () => {
  test('placed nested arrays take all their rows, and a moved constant pointer moves by elements', async () => {
    expect(errorsOf('data s: *[2][2]u64 @ 32 = [[1, 2], [3, 4]]\ndata t @ 40 = [9:u32]')).toEqual(['cannot place t at 40: it overlaps s, at 32 to 64'])
    const x = await run('global p: [*]u32 = (8 as [*]u32) + 1\nglobal q: [*]u64 = (64 as [*]u64) - 2\nexport func f() -> u32 => (p as u32) * 1000 + q as u32')
    expect(x.f()).toBe(12048)
    // A constant count is multiplied in 32 bits, as the instruction does
    expect(modWat('export func f(p: [*][16777217]u8) -> u32 => (p + 1073741825) as u32')).toContain('(i32.const 1090519041)')
  })

  test('slices among rows in place, and in a counted array, are their address and length', async () => {
    const x = await run(`
      data s: *[2][2][]u8 = [["ab", "cd"], ["x", "yzw"]]
      data c: *[#][]u8 = ["ab", "cde"]
      export func f() -> u32 => s[0][1].len * 1000 + (s[1][1][2] ?? 0) as u32
      export func g() -> u32 => c.len * 100 + (if let t = c[..][1] { t.len * 10 + (t[2] ?? 0) as u32 - 0x60 } else { 0 })
    `)
    expect(x.f()).toBe(2000 + 0x77)
    expect(x.g()).toBe(200 + 30 + 5)
  })

  test('bytes laid out again aligned keep the unaligned copy', () => {
    const wat = modWat('data a = [1:u8, 2, 0, 0, 0, 7]\ndata b = [5:u8, 0, 0, 0, 0, 7]\ndata c: *[#]u8 = [7]\ndata pad = [9:u8]\ndata d: *[#]u32 = [7]\nexport func f() -> u32 => c.len + d.len')
    expect(wat).toContain('"\\01\\00\\00\\00\\07")  ;; c: *[#]u8')
    expect(wat).toContain('"\\01\\00\\00\\00\\07")  ;; d: *[#]u32')
  })

  test('a string is a whole number of elements, a slot of a *[!]T is writable, and pointers of two shapes do not compare', () => {
    expect(errorsOf('data a: *[#]u32 = "abc"\ndata b: [*]u32 = "abcd"')).toEqual(['cannot assign a string of 3 bytes to *[#]u32: it is no whole number of u32 elements'])
    expect(errorsOf('data z: *[!]u8 = "ab"\nfunc f(q: *mut *[!]u8) { q.* = z }')).toEqual([])
    expect(errorsOf('func a(p: *[2]u8, q: [*]u8) -> bool => p == q\nfunc b(p: *mut u8, q: *u8, r: ?*u8) -> bool => p == q && r == q')).toEqual([
      "'==' cannot be applied to *[2]u8 and [*]u8: pointers of two types compare as numbers, (p as u32) == (q as u32)",
    ])
  })

  test('a slice among rows counts what it lays out, a repeated row lays out cells of its own, and rows are aligned for their elements', async () => {
    const x = await run(`
      data a: *[#][]u8 = [["ab", "c"]]
      data b: *[1][1][]u8 = [[["ab", "c"]]]
      export func f() -> u32 => (if let t = a[..][0] { t.len } else { 9 }) * 10 + b[0][0].len
      data r: *[2][2]*mut [1]u32 = [[mut [3]; 2]; 2]
      export func g() -> u32 {
        r[0][0][0] = 77
        return r[1][0][0] + r[0][1][0] * 100
      }
    `)
    expect(x.f()).toBe(33)
    expect(x.g()).toBe(303)
    expect(errorsOf('data a: *[2][2]u8 @ 1 = [[1, 2], [3, 4]]\ndata b: *[2][2]u64 @ 4 = [[1, 2], [3, 4]]')).toEqual(['cannot place b at 4: a [2]u64 is aligned to 8 bytes'])
  })

  test('a repeated mutable value is a cell in each copy, a literal apart inside rows is constant, and an optional pointer compares with its own shape', async () => {
    const x = await run(`
      data a: *[2]*mut u32 = [mut 7; 2]
      export func f() -> u32 {
        a[0].* = 9
        return a[0].* * 10 + a[1].*
      }
    `)
    expect(x.f()).toBe(97)
    const y = await run(`
      data a: *[2]?*mut u32 = [mut 7; 2]
      data b: *[2][2]*mut u32 = [[mut 7; 2]; 2]
      export func f() -> u32 {
        b[0][0].* = 8
        return (if let p = a[1] { p.* } else { 0 }) * 100 + b[1][1].* * 10 + b[0][1].*
      }
    `)
    expect(y.f()).toBe(777)
    const z = await run(`
      type P = (x: u32, y: u32)
      data b: *[2]*mut P = [mut (1, 2); 2]
      export func f(x: u8) -> u32 {
        b[0].x = 7
        let a: *[#]u8 = &["ab", x]
        let s: []u8 = &[[1, x], [x; 2], "z", x]
        return b[1].x * 1000 + ((a[..][2] ?? 0) as u32) * 100 + ((s[2] ?? 0) as u32) * 10 + ((s[5] ?? 0) as u32)
      }
    `)
    expect(z.f(3)).toBe(1333)
    const w = await run(`
      type P = (p: *mut u32, n: u32)
      data a: *[2]*mut P = [mut (mut 7, 1); 2]
      export func f(x: u8) -> u32 {
        let b: []u8 = &[[x, 1]; 2]
        a[0].p.* = 9
        return a[1].p.* * 100 + ((b[2] ?? 0) as u32) * 10 + ((b[3] ?? 0) as u32)
      }
    `)
    expect(w.f(3)).toBe(731)
    const v = await run(`
      type P = (a: *mut [1]u32)
      enum E { A(*mut u32), B }
      data s: *[2]P = [(a: mut [7]); 2]
      data e: *[2]E = [A(mut 7); 2]
      export func f() -> u32 {
        s[0].a[0] = 2
        if let A(p) = e[0] { p.* = 8 }
        let k = if let A(p) = e[1] { p.* } else { 0 }
        return s[1].a[0] * 10 + k
      }
    `)
    expect(v.f()).toBe(77)
    const u = await run(`
      type S = (s: []mut u8, n: u32)
      type Q = (p: *mut u8, n: u32)
      data b: *[2]S = [(s: mut ["ab", "cd"], n: 0); 2]
      data q: *[1000]Q = [(p: 0 as *mut u8, n: 0); 1000]
      export func f() -> u32 => b[0].s.len * 10 + b[1].s.len + q[999].n
    `)
    expect(u.f()).toBe(44)
    const t = await run(`
      data a: *[2][]mut *mut u32 = [mut [mut 7]; 2]
      data c: *[4]u8 = ["ab"; 2]
      export func f() -> u32 {
        if let p = a[0][0] { p.* = 9 }
        return (if let q = a[1][0] { q.* } else { 0 }) * 1000 + c[3]
      }
    `)
    expect(t.f()).toBe(7098)
    expect(errorsOf('data a: *[2][2]u8 = [["ab"; 2], [5, 6]]')).toEqual(['cannot assign 4 elements to [2]u8'])
    const al = await run(`
      data d: *[#]u256 = [1, 2]
      data e: *[#]u64 = [1, 2]
      export func f() -> u32 => ((d as u32) % 32) + ((e as u32) % 8) + d.len * 10 + e.len
    `)
    expect(al.f()).toBe(22)
    expect(errorsOf('func g(p: *[#][2]G) -> u32 => p.len\ntype G = (u32) -> u32')).toEqual(['*[#][2]G is no type: a function value has no place in memory, so no counted array holds one'])
    expect(errorsOf('data p: *[1][1]*mut [2]u32 = [[[1, 2]]]\ntype F = (u32) -> u32\nexport func f(p: *[#]F) -> u32 => p.len\nexport func g(p: [*]F) -> u32 => (p + 1) as u32')).toEqual([
      'a literal is constant: write `mut [1, 2]` for a *mut [2]u32',
      '*[#]F is no type: a function value has no place in memory, so no counted array holds one',
      "'+' cannot be applied to [*]F and int(1): a many-pointer to F, which has no size, can't be moved",
    ])
    expect(errorsOf('export func f() -> [][2]u32 => &[["abc", "abc"]]\nexport func g() -> [][2]u8 => &[["a", "b"]]')).toEqual([
      'cannot use a string literal among u32 elements — a string is bytes ([]u8); write the u32 elements as an array literal ([1, 2, 3])',
      'cannot use a string literal among u32 elements — a string is bytes ([]u8); write the u32 elements as an array literal ([1, 2, 3])',
    ])
    expect(errorsOf('type P = (p: *mut u32, n: u32)\nexport func f(x: u32) -> *[2]P => &[(p: mut 7, n: x); 2]')).toEqual(['an element of *[2]P is laid out at compile time: its values must be constants', '`mut 7` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut 7` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it'])
    expect(errorsOf('type P = (a: *mut [1]u32)\nexport func f(x: u32) -> *[2]P => &[(a: mut [x]); 2]\nexport func g(p: *mut [1]u32) -> *[2]P => &[(a: p); 2]')).toEqual(['an element of *[2]P is laid out at compile time: its values must be constants', '`mut [x]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it'])
    expect(errorsOf('type Q = (x: u32, y: u32)\nexport func g(x: u32) -> *[2][1]*mut Q => &[[mut (x, 2)]; 2]')).toEqual(['an element of *[2][1]*mut Q is laid out at compile time: its values must be constants'])
    expect(errorsOf('type P = (x: u32, y: u32)\nexport func f(x: u32) -> *[2]*mut P => &[mut (x, 2); 2]')).toEqual(['an element of *[2]*mut P is laid out at compile time: its values must be constants'])
    expect(errorsOf('data a: *[#]u32 = ["abc"; 2]')).toEqual(['cannot use a string literal among u32 elements — a string is bytes ([]u8); write the u32 elements as an array literal ([1, 2, 3])'])
    expect(errorsOf('func f(p: *[2]u8, s: []u8) -> bool => p == s\nfunc g(p: *[2]u8, s: []u8) -> bool => p[..] == s')).toEqual([
      "'==' cannot be applied to *[2]u8 and []u8: a pointer is no slice: compare p[..] == s",
    ])
    expect(errorsOf('export func f(n: u32) -> *[1][1]*[1]u32 => &[[[n]]]')).toEqual(['an element of *[1][1]*[1]u32 is laid out at compile time: its values must be constants'])
    expect(errorsOf('func f(p: ?[*]u8, q: *[2]u8) -> bool => p == q\nfunc g(p: ?*[2]u8, q: *[2]u8) -> bool => p == q && p != none')).toEqual([
      "'==' cannot be applied to ?[*]u8 and *[2]u8: pointers of two types compare as numbers, (p as u32) == (q as u32)",
    ])
  })
})

// #412: a *[#]T's count is the elements as laid out, a string among bytes
// being its bytes, not the elements written.
describe('a count', () => {
  const sum = 'func sum(s: []u8) -> u32 {\n  let n: u32 = 0\n  for x in s { n += x as u32 }\n  return n\n}\n'

  test('counts the bytes of strings among bytes, repeated or not, in data and in code', async () => {
    const x = await run(`${sum}
      data a: *[#]u8 = ["abc", "de"]
      data b: *[#]u8 = ["-="; 3]
      data c: *[#]u8 = [1, "ab", (3)]
      data d: *[#]u8 = ["ab", ""]
      export func lens() -> u32 => a.len * 1000 + b.len * 100 + c.len * 10 + d.len
      export func sums() -> u32 => sum(a[..]) * 10000 + sum(c[..])
      export func local() -> u32 {
        let p: *[#]u8 = &["ab", "c"]
        return p.len
      }
    `)
    expect([x.lens(), x.local()]).toEqual([5642, 3])
    expect(x.sums()).toBe((97 + 98 + 99 + 100 + 101) * 10000 + 1 + 97 + 98 + 3)
  })

  test('placed data after it is checked for overlap, by the elements as laid out', async () => {
    const long = 'x'.repeat(100)
    const x = await run(`data a: *[#]u8 @ 16 = ["${long}", "${long}"]\nexport func f() -> u32 => a.len`)
    expect(x.f()).toBe(200)
    expect(errorsOf(`data a: *[#]u8 @ 16 = ["${long}", "${long}"]\ndata b @ 215 = [1:u8]`)).toEqual(['cannot place b at 215: it overlaps a, at 12 to 216'])
    expect(errorsOf(`data a: *[#]u8 @ 16 = ["ab"; 3]\ndata b @ 22 = [1:u8]`)).toEqual([])
    expect(errorsOf(`data a: *[#]u8 @ 16 = ["ab"; 3]\ndata b @ 21 = [1:u8]`)).toEqual(['cannot place b at 21: it overlaps a, at 12 to 22'])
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

  test('a string for wider counted or terminated elements is a whole number of them', () => {
    expect(errorsOf('data a: *[#]u16 = "abc"')).toEqual(['cannot assign a string of 3 bytes to *[#]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[!]u32 = "abcde"')).toEqual(['cannot assign a string of 5 bytes to *[!]u32: it is no whole number of u32 elements'])
    expect(modWat('data a: *[#]u16 = "abcd"\nexport func f() -> u32 => a as u32')).toContain('"\\02\\00\\00\\00abcd"')
    // also in a repeat, a row and for elements that are no numbers
    const among = 'cannot use a string literal among u16 elements — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])'
    expect(errorsOf('data a: *[#]u16 = ["abc"; 1]')).toEqual([among])
    expect(errorsOf('data a: *[1]u16 = ["ab"; 1]')).toEqual([among])
    expect(errorsOf('data a: *[2]*[#]u16 = ["abc", "ab"]')).toEqual(['cannot assign a string of 3 bytes to *[#]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[#]*u8 = "abc"')).toEqual(['cannot assign a string literal to *[#]*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal'])
    expect(errorsOf('data a: *[#](u8, u8) = "abc"')).toEqual(['cannot assign a string of 3 bytes to *[#](u8, u8): it is no whole number of (u8, u8) elements'])
  })

  test('a string is no bytes for elements that are structs or addresses', () => {
    const among = (t: string) => `cannot use a string literal among ${t} elements — a string is bytes ([]u8); write the ${t} elements as an array literal`
    expect(errorsOf('data a: *[#](u8, u8) = ["abc"; 1]')).toEqual([among('(u8, u8)')])
    expect(errorsOf('data a: *[1](u8, u8) = ["ab"]')).toEqual([among('(u8, u8)')])
    expect(errorsOf('data a: [](a: u8) = ["ab"]')).toEqual([among('(a: u8)')])
    const whole = (t: string, e: string) => `cannot assign a string literal to ${t} — a string is bytes ([]u8); write the ${e} elements as an array literal`
    expect(errorsOf('data a: *[#][]u8 = "abcdefgh"')).toEqual([whole('*[#][]u8', '[]u8')])
    expect(errorsOf('data a: *[1][]u8 = "abcdefgh"')).toEqual([whole('*[1][]u8', '[]u8')])
    expect(errorsOf('data a: *[1]*u8 = "abcd"')).toEqual([whole('*[1]*u8', '*u8')])
  })

  test('a value known at run time is stored after the count and the strings before it', async () => {
    const long = 'a'.repeat(127)
    const x = await run(`
      export func f(x: u8) -> u32 {
        let p: *[#]u8 = &["abc", x, "d"]
        let s = p[..]
        return s.len * 1000 + (s[3] ?? 0) as u32 * 10 + (s[4] ?? 0) - 'd' as u32
      }
      export func g(x: u8) -> u32 {
        let p: *[5]u8 = &["abc", x, "d"]
        let s: []u8 = &["ab", x]
        return p[3] as u32 * 1000 + (s[2] ?? 0) as u32 * 10 + s.len
      }
      export func h(x: u16) -> u32 {
        let p: *[#]u16 = &[1, x]
        return p.len * 1000 + (p[..][1] ?? 0) as u32
      }
      export func k(x: u8) -> u32 {
        let p: *[#]u8 = &["${long}", x]
        return p.len * 1000 + (p[..][127] ?? 0) as u32
      }
    `)
    expect([x.f(9), x.g(9), x.h(9), x.k(9)]).toEqual([5090, 9093, 2009, 128009])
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
        let p: *[#]u8 = &[0; 100000]
        return p.len
      }
    `)
    expect([x.f(9), x.g(9), x.k(9), x.m(9), x.big()]).toEqual([3029, 3093, 4099, 6099, 100000])
  })

  test('a counted or terminated row given a string is a whole number of its elements', () => {
    expect(errorsOf('data a: *[2]*[#]u16 = ["abc", "de"]')).toEqual(['cannot assign a string of 3 bytes to *[#]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data a: *[2]*[!]u16 = ["abc", "de"]')).toEqual(['cannot assign a string of 3 bytes to *[!]u16: it is no whole number of u16 elements'])
    const among = 'cannot use a string literal among u16 elements — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])'
    expect(errorsOf('data a: *[2]*[#]u16 = [["abc"], ["de"]]')).toEqual([among, among])
    expect(errorsOf('data p: [*][2]u8 = "ab"')).toEqual(['cannot assign a string literal to [*][2]u8 — a string is bytes ([]u8); write the [2]u8 elements as an array literal'])
    expect(errorsOf('data r: *[2][2]u8 = [["a", "b"], ["cd"]]')).toEqual([])
    expect(errorsOf('data a: [][]*[4]u8 = [[["ab"; 2]]]\ndata b: *[4]u8 = ["ab"; 2]')).toEqual([])
    expect(errorsOf('data a: *[4]u8 = ["ab"; 3]')).toEqual(['cannot assign 6 elements to *[4]u8'])
    expect(errorsOf('data a: *[4]u8#16 = ["ab"; 2]').length).toBeGreaterThan(0)
    expect(errorsOf('data a: *[4]u8#16 = [("ab"); 2]').length).toBeGreaterThan(0)
    expect(errorsOf('export func g(x: u8) -> u32 {\n  let p: *[4]u8 = &[[x; 2]; 4]\n  return p[0] as u32\n}')).toEqual(['cannot assign [2]u8 to u8'])
    expect(errorsOf('func f() -> *[#]u16 => "abc"')).toEqual(['cannot assign a string of 3 bytes to *[#]u16: it is no whole number of u16 elements'])
    expect(errorsOf('data p: [][]*[#]u16 = [["abc"]]')).toEqual(['cannot assign a string of 3 bytes to *[#]u16: it is no whole number of u16 elements'])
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

  test('counts wide numbers by their own width', async () => {
    // ten u128s are 160 bytes after a header of 16 (they are aligned to 16)
    const x = await run('data a: *[#]u128 @ 16 = [7; 10]\nexport func f() -> u32 => a.len * 1000 + (a as [*]u8)[0] as u32')
    expect(x.f()).toBe(10007)
    expect(errorsOf('data a: *[#]u128 @ 16 = [7; 10]\ndata b @ 175 = [1:u8]')).toEqual(['cannot place b at 175: it overlaps a, at 0 to 176'])
    expect(errorsOf('data a: *[#]u128 @ 16 = [7; 10]\ndata b @ 176 = [1:u8]')).toEqual([])
    expect(modWat('data a: *[#]u128 = [1, 2]\nexport func f() -> u32 => a as u32')).toContain('\\02\\00\\00\\00\\01')
    // a *[!]u64 ends with a whole u64 of zeros: what follows starts after it
    expect(errorsOf('data z: *[!]u64 @ 16 = [1, 2]\ndata b @ 39 = [1:u8]')).toEqual(['cannot place b at 39: it overlaps z, at 16 to 40'])
  })
})

// for &x in xs: each element's address, the loop form of &xs[i] (5.19)
describe('element addresses', () => {
  test('a loop binds each element\'s address, as writable as the sequence, with an index too', async () => {
    const x = await run(`
      type P = (x: i32, vx: i32)
      data ps: *mut [3]P = mut [(1, 10), (2, 20), (3, 30)]
      data m: *[2][3]i32 = [[1, 2, 3], [4, 5, 6]]
      data z: *[!]u8 = "abc"
      data c: *[#]u16 = [7, 8]
      data opt: *mut [2]?*u8 = mut [none, none]
      export func step() -> i32 {
        for &p in ps { p.x += p.vx }
        let t: i32 = 0
        for i, &p in ps { t += p.x * (i as i32 + 1) }
        return t
      }
      export func sum() -> i32 {
        let t: i32 = 0
        for &row in m { for x in row { t += x } }
        return t
      }
      export func walks() -> u32 {
        let n: u32 = 0
        for &b in z { n += b.* as u32 }
        for &w in c { n += w.* as u32 }
        return n
      }
      export func slots() -> u32 {
        let n: u32 = 0
        for &q in opt { if q.* == none { n += 1 } }
        return n
      }
      export func clear(s: []mut u8) -> u32 {
        for &b in s { b.* = 0 }
        let t: u32 = 0
        for b in s { t += b as u32 }
        return t
      }
      export func ranged() -> i32 {
        let t: i32 = 0
        for &x in (&m[1])[1..3] { t += x.* }
        return t
      }
    `)
    expect(x.step()).toBe(11 + 22 * 2 + 33 * 3)
    expect(x.sum()).toBe(21)
    expect(x.walks()).toBe(97 + 98 + 99 + 15)
    expect(x.slots()).toBe(2)
    expect(x.ranged()).toBe(11)
  })

  test('the slice cstr makes is one value: its length is scanned from its own pointer', async () => {
    const x = await run('data z: *[!]u8 = "abc"\nexport func f() -> u8 => if let p = &cstr(z)[0] { p.* } else { 0 }\nexport func g() -> u8 => cstr(z)[1] ?? 0')
    expect([x.f(), x.g()]).toEqual([97, 98])
  })

  test('the walk loads nothing, as the index loop written by hand', () => {
    const wat = modWat('type P = (x: i32, vx: i32)\nexport func f(ps: *mut [4]P) {\n  for &p in ps { p.x += 1 }\n}')
    expect(wat).not.toContain('i32.load offset=4')
  })

  test('a count loop, an array in registers and a read-only sequence are refused', () => {
    expect(errorsOf('func a(n: u32) { for &i in n { } }\nfunc b(v: [3]u32) { for &x in v { } }\nfunc c(s: []u8) { for &x in s { x.* = 1 } }\nfunc d(z: *[!]u8) { for &x in z { x.* = 1 } }\nfunc e(o: ?[]u8) { for &x in o { } }')).toEqual([
      'a count loop has no elements to take the address of: for i in n counts',
      'for &x takes the address of each element: [3]u32 is held in registers, which have no addresses',
      'cannot write through const pointer — use *mut for mutable access',
      'cannot write through const pointer — use *mut for mutable access',
      "cannot iterate over ?[]u8: it may be none — resolve it with 'if let' or '??' first",
    ])
  })
})
