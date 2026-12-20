import { describe, expect, test } from 'bun:test'
import { buildDataSection, DataSectionBuilder, dataToWat } from './data-pack'
import { typecheck } from './checker'
import { parse } from './parser'

// The data of a module, and where each of its literals is
function layout(source: string) {
  const check = typecheck(parse(source).module!)
  expect(check.errors.map((e) => e.message)).toEqual([])
  const { dataBuilder, literalRefs } = buildDataSection(check.literals, check.types, check)
  return { ...dataBuilder.result(), refs: check.literals.map((lit) => literalRefs.get(lit.id)!) }
}

describe('constant data is there once', () => {
  test('the same bytes, whatever they are written as', () => {
    const { entries, refs } = layout('data a: *[!]u8 = "hello"\ndata b: *[!]u8 = "hello"\ndata c: *[!]u8 = [104, 101, 108, 108, 111]\ndata d: *[!]u8 = "help"')
    expect(refs.map((r) => r.ptr)).toEqual([8, 8, 8, 14])
    expect(entries).toHaveLength(2)
  })

  test('also inside other data, which is laid out first where it ends with a zero', () => {
    const { refs, totalSize } = layout('data part: []u8 = "ell"\ndata plain: []u8 = "hello"\ndata ended: *[!]u8 = "hello"')
    expect(refs).toEqual([{ ptr: 9, len: 3 }, { ptr: 8, len: 5 }, { ptr: 8, len: 6 }])
    expect(totalSize).toBe(8 + 6)
  })

  test('once aligned, the aligned copy is the one for what is aligned (#421)', () => {
    const { refs, entries } = layout('data odd: *[!]u8 = [1, 2, 3, 4, 5]\ndata a = [0x05040302:u32]\ndata b = [0x05040302:u32]\ndata c = [0x05040302:u32]\ndata raw: []u8 = [2, 3, 4, 5]')
    expect(refs.map((r) => r.ptr)).toEqual([8, 16, 16, 16, 16])
    expect(entries).toHaveLength(2)
  })
})

describe('the place of a literal', () => {
  test('a table of slices placed at an address is there, and its rows are laid out apart (#419)', () => {
    expect(dataToWat(layout('data t: *[2][]u8 @ 100 = ["AB", "C"]'))).toEqual([
      '(data (i32.const 8) "AB")',
      '(data (i32.const 10) "C")',
      '(data (i32.const 100) "\\08\\00\\00\\00\\02\\00\\00\\00\\0a\\00\\00\\00\\01")  ;; [8, 2, 10, 1]',
    ])
  })

  test('an empty literal after data that fills memory has an address in it (#422)', () => {
    for (const empty of ['data c: *[!]u8 = []', 'data c: []u32 = []', 'data c: *mut [0]u8 = mut []', 'data c: []mut u8 = mut []']) {
      const { refs } = layout(`data pad @ 8 = [0:u8; 4294967288]\n${empty.replace('*[!]u8', '*[0]u8')}`)
      expect(refs.map((r) => r.ptr)).toEqual([8, 8])
    }
  })
})

describe('buildDataSection', () => {
  // A module the checker rejects: the second literal has a float for an i32.
  const check = typecheck(parse('data ok = [1, 2]\ndata bad: *[2]i32 = [1:i32, 2.5]').module!)

  test('a literal that cannot be laid out stops the build', () => {
    expect(check.errors.map(e => e.message)).toEqual(['cannot assign float(2.5) to i32'])
    expect(() => buildDataSection(check.literals, check.types)).toThrow('Cannot serialize float literal')
  })

  test('tolerant, it is left out and the others are laid out', () => {
    const { literalRefs } = buildDataSection(check.literals, check.types, { tolerant: true })
    expect([...literalRefs.values()]).toEqual([{ ptr: 8, len: 8 }])
  })
})

describe('arrays of arrays and tables', () => {
  // The bytes of a module's data section, as 32-bit words from address 8.
  const words = (source: string): number[] => {
    const check = typecheck(parse(source).module!)
    expect(check.errors.map(e => e.message)).toEqual([])
    const section = buildDataSection(check.literals, check.types).dataBuilder.result()
    const memory = new Uint8Array(section.totalSize)
    for (const entry of section.entries) memory.set(entry.bytes, entry.offset)
    return Array.from(new Uint32Array(memory.buffer.slice(8)))
  }

  test('the rows of an array of arrays lie in place, one after another', () => {
    expect(words('data m: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]')).toEqual([7, 1, 2, 3, 4, 5])
    expect(words('data s: [][2]i32 = [[7, 1], [3, 4]]')).toEqual([7, 1, 3, 4])
    expect(words('data p: [*][2]i32 = [[7, 1], [3, 4]]')).toEqual([7, 1, 3, 4])
  })

  test('a repeated row is a row for each element', () => {
    expect(words('data c: *[3][2]i32 = [[1, 2]; 3]')).toEqual([1, 2, 1, 2, 1, 2])
  })

  test('a table of row pointers lays its rows apart, a row written twice once', () => {
    expect(words('data t: *[2]*[2]i32 = [[7, 1], [3, 4]]')).toEqual([7, 1, 3, 4, 8, 16])
    expect(words('data t: *[2]*[2]i32 = [[7, 1], [7, 1]]')).toEqual([7, 1, 8, 8])
  })

  test('the rows a mutable table points at are its own', () => {
    expect(words('data a: *[2]i32 = [0, 0]\ndata b: *mut [2]*mut [2]i32 = mut [[0; 2]; 2]')).toEqual([0, 0, 0, 0, 0, 0, 16, 24])
  })
})

describe('zeros', () => {
  const sectionOf = (source: string) => {
    const check = typecheck(parse(source).module!)
    expect(check.errors.map(e => e.message)).toEqual([])
    return buildDataSection(check.literals, check.types).dataBuilder.result()
  }

  test('a buffer of zeros costs nothing to lay out, however large', () => {
    // 2 GiB: as bytes, more memory than the compiler has. It keeps its place
    // and size, and has no bytes to write. (The last one ends at 4 GiB.)
    const section = sectionOf('data space = mut [0:u8; 2147483648]\ndata tail = [7:u8]\ndata table = [0:u32; 536870909]')
    expect(section.entries.map((e) => [e.offset, e.length, e.head.length])).toEqual([
      [8, 2147483648, 0],
      [2147483656, 1, 1],
      [2147483660, 2147483636, 0],
    ])
    expect(dataToWat(section)).toEqual([
      '  ;; 2147483648 zero bytes at 0x8 — 2147483648 zero bytes',
      '(data (i32.const 2147483656) "\\07")  ;; 1 bytes',
      '  ;; 2147483636 zero bytes at 0x8000000c — 2147483636 zero bytes',
    ])
  })

  test('a segment stops at the last byte that is not zero, and the zeros after it still hold their place', () => {
    const source = 'data a = [1:u32, 2, 0]\ndata b = [0:u8, 0, 0]\ndata c = [2:u8, 0]\ndata d: *[2]u16 = [0, 3]\ndata e = [0:u8; 9]'
    expect(dataToWat(sectionOf(source))).toEqual([
      '(data (i32.const 8) "\\01\\00\\00\\00\\02")  ;; [1, 2, 0]',
      '(data (i32.const 20) "\\00\\00\\03")  ;; [196608]',
    ])
    // b is three of a's zeros, c is a's 2 and the zero after it, and e the
    // last seven of a's zeros and the first two of d's: found in the zeros
    // that are only counted, as in bytes written out.
    const check = typecheck(parse(source).module!)
    const refs = [...buildDataSection(check.literals, check.types).literalRefs.values()]
    expect(refs.map((r) => r.ptr)).toEqual([8, 9, 12, 20, 13])
  })
})
