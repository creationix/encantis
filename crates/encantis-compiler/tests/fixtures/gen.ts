// Writes the fixtures the Rust port is compared with: what the TypeScript
// compiler's own types.ts, utils.ts and wide-int.ts give for the inputs
// listed here. tests/fixtures.rs builds the same inputs and asserts the same
// results.
//
//   bun crates/encantis-compiler/tests/fixtures/gen.ts
//
// Run it again when one of those files changes, and port the change.
import { join } from 'node:path'
import * as T from '../../../../packages/compiler/types'
import * as U from '../../../../packages/compiler/utils'
import { wideHelpersFor } from '../../../../packages/compiler/wide-int'

// One row to a line, so that a change shows as the rows that changed
const rows = (value: unknown): string =>
  Array.isArray(value)
    ? `[\n${value.map((row) => JSON.stringify(row)).join(',\n')}\n]`
    : `{\n${Object.entries(value as object).map(([key, list]) => `${JSON.stringify(key)}: ${rows(list)}`).join(',\n')}\n}`
const out = (name: string, value: unknown) => Bun.write(join(import.meta.dir, name), `${rows(value)}\n`)

// A random stream that is the same each run (xorshift64)
function rng(seed: bigint) {
  let x = seed | 1n
  return () => {
    x ^= (x << 13n) & 0xffffffffffffffffn
    x ^= x >> 7n
    x ^= (x << 17n) & 0xffffffffffffffffn
    return x
  }
}

// === types ===

// A type, described so that both sides can build it:
//   "i32", "void"                      a primitive, VOID
//   { p: "u8", max: 16 }               u8#16
//   { ptr: T, b?, m?, o? }             pointer(T, boundary, mutable, optional)
//   { sl: T, m?, o? }                  slice(T, mutable, optional)
//   { arr: T, sizes: [4, "_"] | null } array(T, sizes)
//   { tup: [[name | null, T], ...] }   tuple(fields)
//   { fn: [fields, fields] }           func(params, returns)
//   { int: "5", bits? }                comptimeInt
//   { float: 1.5 }                     comptimeFloat
//   { list: [T, ...] }                 comptimeList
//   { lit: T, count: 3 }               comptimeArrayLiteral
//   { named: "Pt", ty: T }             named
//   { host: "Canvas", o? }             hostRef
//   { enum: [[name, fields | null], ...], name? }
//   { ref: "Node" }                    forwardRef("Node"), resolved to the
//                                      definition of that name where there is one
//   { use: "Node" }                    the definition of that name, as its name
// A definition (defs) is resolved as the checker resolves a declaration: the
// forward references to its name are given named(name, type) as their target.
type Desc = string | { [key: string]: unknown }
type FieldDesc = [string | null, Desc]

const node: Desc = { tup: [['next', { ptr: { ref: 'Node' }, o: true }], ['value', 'u32']] }
const defs: [string, Desc][] = [
  ['Pt', { tup: [['x', 'f64'], ['y', 'f64']] }],
  ['Node', node],
  // Two that refer to each other
  ['Even', { tup: [['odd', { ptr: { ref: 'Odd' }, o: true }], ['n', 'u8']] }],
  ['Odd', { tup: [['even', { ptr: { ref: 'Even' }, o: true }], ['n', 'u8']] }],
  // The same shape as Node under another name
  ['Chain', { tup: [['next', { ptr: { ref: 'Chain' }, o: true }], ['value', 'u32']] }],
  ['Row', { arr: 'u16', sizes: [3] }],
  ['Text', { arr: 'u8', sizes: ['!'] }],
  ['Canvas', { host: 'Canvas' }],
  ['Color', { enum: [['Red', null], ['Rgb', [['r', 'u8'], ['g', 'u8'], ['b', 'u8']]], ['Grey', [[null, 'u8']]]], name: 'Color' }],
  ['Tree', { enum: [['Leaf', [[null, 'i64']]], ['Pair', [['l', { ptr: { ref: 'Tree' } }], ['r', { ptr: { ref: 'Tree' } }]]]], name: 'Tree' }],
  // Holds itself by value: an error said elsewhere, cut where it comes round
  ['Self', { tup: [['me', { ref: 'Self' }], ['n', 'u8']] }],
  ['Wide', { tup: [['a', 'u128'], ['b', 'i256'], ['c', 'u512']] }],
]

const prims = ['i8', 'i16', 'i32', 'i64', 'i128', 'i256', 'i512', 'u8', 'u16', 'u32', 'u64', 'u128', 'u256', 'u512', 'f32', 'f64', 'bool']
const types: Desc[] = [
  ...prims,
  'void',
  { p: 'u8', max: 16 }, { p: 'u8', max: 8 }, { p: 'u32', max: 0 }, { p: 'u64', max: 1e21 }, { p: 'u16', max: 300 },
  // Pointers
  { ptr: 'u32' }, { ptr: 'u32', m: true }, { ptr: 'u32', o: true }, { ptr: 'u32', b: true }, { ptr: 'i32' }, { ptr: 'f32', m: true },
  { ptr: 'u8', m: true, o: true }, { ptr: { ptr: 'u32' } }, { ptr: 'void' }, { ptr: 'u64' }, { ptr: 'f64', m: true },
  { ptr: { arr: 'u32', sizes: null } }, { ptr: { arr: 'u32', sizes: null }, m: true }, { ptr: { arr: 'u32', sizes: null }, o: true },
  { ptr: { arr: 'u8', sizes: null } }, { ptr: { ptr: { arr: 'u32', sizes: null } } },
  { ptr: { arr: 'u8', sizes: [4] } }, { ptr: { arr: 'u8', sizes: [4] }, m: true }, { ptr: { arr: 'u8', sizes: [4] }, o: true },
  { ptr: { arr: 'u8', sizes: [5] } }, { ptr: { arr: 'u8', sizes: ['!'] } }, { ptr: { arr: 'u8', sizes: ['?'] } }, { ptr: { arr: 'u8', sizes: ['_'] } },
  { ptr: { arr: 'u8', sizes: [4, 3] } }, { ptr: { arr: 'u8', sizes: [12] } }, { ptr: { arr: 'i32', sizes: ['_', '_'] } },
  { ptr: { arr: { arr: 'u8', sizes: [3] }, sizes: [4] } }, { ptr: { arr: { arr: 'u8', sizes: ['!'] }, sizes: [2] }, m: true },
  { ptr: { arr: { arr: 'u8', sizes: [2, 2] }, sizes: null } }, { ptr: { arr: { arr: 'u8', sizes: ['_'] }, sizes: [2] } },
  { ptr: { use: 'Row' } }, { ptr: { use: 'Row' }, m: true }, { ptr: { use: 'Text' } }, { ptr: { arr: 'u16', sizes: [3] } },
  { ptr: { use: 'Pt' } }, { ptr: { use: 'Pt' }, m: true }, { ptr: { tup: [['x', 'f64'], ['y', 'f64']] } }, { ptr: { use: 'Node' }, o: true },
  // Slices
  { sl: 'u32' }, { sl: 'u32', m: true }, { sl: 'u32', o: true }, { sl: 'u8' }, { sl: 'u16' }, { sl: 'i32' }, { sl: { sl: 'u32' } },
  { sl: { arr: 'u8', sizes: [3] } }, { sl: { arr: 'u8', sizes: [3] }, m: true }, { sl: { use: 'Row' } }, { sl: { use: 'Node' } },
  { sl: { p: 'u8', max: 16 } }, { sl: { use: 'Color' } },
  // Arrays
  { arr: 'u8', sizes: [4] }, { arr: 'u8', sizes: [4, 3] }, { arr: { arr: 'u8', sizes: [3] }, sizes: [4] }, { arr: 'u16', sizes: [4] },
  { arr: 'u8', sizes: ['_'] }, { arr: 'i32', sizes: ['_'] }, { arr: { arr: 'i32', sizes: ['_'] }, sizes: ['_'] }, { arr: { int: '1' }, sizes: ['_'] },
  { arr: 'u8', sizes: ['!'] }, { arr: 'u8', sizes: ['?'] }, { arr: 'u8', sizes: ['!', '!'] }, { arr: 'u32', sizes: null }, { arr: 'u8', sizes: [] },
  { arr: 'u8', sizes: [0] }, { arr: 'u64', sizes: [1073741824] }, { arr: { arr: 'u128', sizes: [4294967295] }, sizes: [4294967295] },
  { arr: 'u8', sizes: [1e21, 1e21] }, { arr: { use: 'Pt' }, sizes: [2] }, { arr: { use: 'Canvas' }, sizes: [3] }, { arr: { sl: 'u8' }, sizes: [2] },
  { arr: 'void', sizes: [5] }, { arr: { use: 'Color' }, sizes: [2] },
  // Tuples and structs
  { tup: [] }, { tup: [[null, 'f64'], [null, 'f64']] }, { tup: [['y', 'f64'], ['x', 'f64']] }, { tup: [['x', 'f32'], ['y', 'f32']] },
  { tup: [[null, 'f64']] }, { tup: [[null, { tup: [[null, 'f64'], [null, 'f64']] }]] },
  { tup: [['used', 'bool'], ['hash', 'u32'], ['key', { sl: 'u32' }]] }, { tup: [['a', 'u8'], ['b', 'i16'], ['c', 'u64'], ['d', 'f32']] },
  { tup: [['tag', 'u8'], ['v', { arr: 'i32', sizes: [3] }]] }, { tup: [[null, 'u8'], [null, 'u128']] }, { tup: [['x', { int: '1' }], ['y', { float: 2.5 }]] },
  { tup: [['x', 'i32'], ['y', 'f64']] }, { tup: [['c', { use: 'Canvas' }], ['n', 'u8']] }, { tup: [['c', { host: 'Canvas', o: true }], ['d', { use: 'Canvas' }]] },
  { tup: [['next', { ptr: { use: 'Node' }, o: true }], ['value', 'u32']] }, { tup: [['', 'u8'], ['len', 'u32']] }, { tup: [['s', { arr: 'u8', sizes: ['!'] }]] },
  { tup: [['a', { use: 'Pt' }], ['b', { use: 'Pt' }]] }, { tup: [['a', { use: 'Color' }], ['n', 'u32']] },
  // Functions
  { fn: [[], []] }, { fn: [[[null, 'u32'], [null, 'u32']], [[null, 'bool']]] }, { fn: [[['a', 'u32']], []] }, { fn: [[], [['q', 'u32'], ['r', 'u32']]] },
  { fn: [[['x', 'u32'], ['y', 'u32']], [[null, 'bool']]] }, { fn: [[], [[null, { tup: [['q', 'u32'], ['r', 'u32']] }]]] },
  { fn: [[['f', { fn: [[[null, 'u32']], [[null, 'u32']]] }]], [[null, 'u32']]] }, { fn: [[[null, 'u32']], [[null, { fn: [[[null, 'u32']], [[null, 'u32']]] }]]] },
  { fn: [[[null, { use: 'Pt' }], [null, { arr: 'u8', sizes: [4] }]], [[null, { use: 'Wide' }]]] }, { fn: [[[null, 'i32']], [[null, 'i32']]] },
  // Comptime
  { int: '0' }, { int: '1' }, { int: '-1' }, { int: '255' }, { int: '256' }, { int: '16' }, { int: '-129' }, { int: '16777217' }, { int: '9007199254740993' },
  { int: '340282366920938463463374607431768211456' }, { int: '-4', bits: true }, { int: '-301', bits: true }, { int: '-1', bits: true },
  { float: 0 }, { float: 1.5 }, { float: 1e21 }, { float: 1e-7 }, { float: -0.1 },
  { list: [] }, { list: [{ int: '1' }, { int: '2' }, { int: '3' }] }, { list: [{ int: '1' }, { int: '300' }] }, { list: [{ float: 1.5 }, { float: 2.5 }] },
  { list: [{ int: '1' }, { float: 2.5 }] }, { list: [{ list: [{ int: '1' }, { int: '2' }] }, { list: [{ int: '3' }, { int: '4' }] }] }, { list: ['u8', 'u8'] },
  { list: [{ list: [] }] }, { list: [{ use: 'Pt' }] }, { list: ['u8', 'u16'] }, { list: [{ arr: 'i32', sizes: ['_'] }] },
  { list: [{ int: '1' }, { int: '2' }, { int: '3' }, { int: '4' }] }, { list: [{ use: 'Canvas' }] },
  { lit: 'u8', count: 3 }, { lit: 'u8', count: 4 }, { lit: 'u8', count: 0 }, { lit: { int: '7' }, count: 4 }, { lit: { lit: 'u8', count: 3 }, count: 4 },
  { lit: { use: 'Canvas' }, count: 2 }, { lit: 'u128', count: 1000000 }, { lit: 'i32', count: 12 },
  // Names, references, hosts, enums
  { use: 'Pt' }, { named: 'Pt', ty: { tup: [['x', 'f64'], ['y', 'f64']] } }, { named: 'Meters', ty: 'f64' }, { named: 'Feet', ty: 'f64' },
  { named: 'Index', ty: { p: 'u8', max: 16 } }, { named: 'Bytes', ty: { sl: 'u8' } }, { named: 'MaybeBytes', ty: { sl: 'u8', o: true } },
  { named: 'P', ty: { ptr: 'u8', o: true } }, { named: 'Canvas', ty: 'i32' }, { named: 'Screen', ty: { use: 'Canvas' } }, { named: 'Canvas', ty: { host: 'Screen' } },
  { use: 'Node' }, { use: 'Chain' }, { use: 'Even' }, { use: 'Odd' }, { use: 'Row' }, { use: 'Text' }, { use: 'Wide' },
  { ref: 'Node' }, { ref: 'Missing' }, { ref: 'Missing' }, { ref: 'Other' }, { ref: 'Pt' }, { ptr: { ref: 'Missing' } }, { named: 'N', ty: { ref: 'Node' } },
  { use: 'Canvas' }, { host: 'Canvas' }, { host: 'Canvas', o: true }, { host: 'Image' }, { host: 'Image', o: true },
  { use: 'Color' }, { use: 'Tree' }, { enum: [['Red', null], ['Rgb', [['r', 'u8'], ['g', 'u8'], ['b', 'u8']]], ['Grey', [[null, 'u8']]]] },
  { enum: [['Red', null], ['Rgb', [['r', 'u8'], ['g', 'u8'], ['b', 'u8']]], ['Grey', [[null, 'u8']]]], name: 'Shade' },
  { enum: [['Red', null], ['Rgb', [['r', 'u8'], ['g', 'u8'], ['b', 'u16']]], ['Grey', [[null, 'u8']]]] }, { enum: [['A', null], ['B', null]] }, { enum: [] },
  { enum: [['I', [[null, 'i32']]], ['F', [[null, 'f32']]], ['L', [[null, 'i64'], [null, 'f32']]], ['D', [[null, 'f64'], [null, 'f64'], [null, 'u8']]]] },
  { enum: [['S', [[null, { sl: 'u8' }]]], ['W', [[null, 'u128']]], ['H', [[null, { use: 'Canvas' }]]], ['U', []]], name: 'Mixed' },
  { enum: [['S', [[null, { arr: 'u8', sizes: ['!'] }]]], ['T', [[null, { arr: 'u8', sizes: ['_'] }]]]] },
  { enum: Array.from({ length: 300 }, (_, i) => [`V${i}`, i % 7 === 0 ? [[null, 'u16']] : null]), name: 'Many' },
  { enum: [['Some', [[null, { use: 'Color' }]]], ['None', null]] },
]

// Types that hold themselves by value: only what cuts them where they come
// round is asked of them (the rest never ends).
const cutTypes: Desc[] = [{ use: 'Self' }, { arr: { use: 'Self' }, sizes: [3] }, { tup: [['a', { use: 'Self' }], ['c', { use: 'Canvas' }]] }]

function build() {
  const defined = new Map<string, T.ResolvedType>()
  const refs = new Map<string, T.ForwardRefRT[]>()
  const fields = (list: FieldDesc[]): T.ResolvedField[] => list.map(([name, type]) => T.field(name, make(type)))
  const make = (d: Desc): T.ResolvedType => {
    if (d === 'void') return T.VOID
    if (typeof d === 'string') return T.primitive(d as T.PrimitiveName)
    const o = d as Record<string, never>
    if ('p' in o) return T.primitive(o.p, o.max)
    if ('ptr' in o) return T.pointer(make(o.ptr), o.b, o.m, o.o)
    if ('sl' in o) return T.slice(make(o.sl), o.m, o.o)
    if ('arr' in o) return T.array(make(o.arr), o.sizes)
    if ('tup' in o) return T.tuple(fields(o.tup))
    if ('fn' in o) return T.func(fields(o.fn[0]), fields(o.fn[1]))
    if ('int' in o) return T.comptimeInt(BigInt(o.int), !!o.bits)
    if ('float' in o) return T.comptimeFloat(o.float)
    if ('list' in o) return T.comptimeList((o.list as Desc[]).map(make))
    if ('lit' in o) return T.comptimeArrayLiteral(make(o.lit), o.count)
    if ('named' in o) return T.named(o.named, make(o.ty))
    if ('host' in o) return T.hostRef(o.host, o.o)
    if ('enum' in o) {
      const variants = (o.enum as [string, FieldDesc[] | null][]).map(([name, payload]) => ({ name, fields: payload === null ? null : fields(payload) }))
      return 'name' in o ? { kind: 'enum', variants, name: o.name } : { kind: 'enum', variants }
    }
    if ('ref' in o) {
      const ref = T.forwardRef(o.ref)
      const to = defined.get(o.ref)
      if (to) ref.target = to
      else refs.set(o.ref, [...(refs.get(o.ref) ?? []), ref])
      return ref
    }
    if ('use' in o) return defined.get(o.use) as T.ResolvedType
    throw new Error(`no type: ${JSON.stringify(d)}`)
  }
  for (const [name, d] of defs) {
    const type = T.named(name, make(d))
    defined.set(name, type)
    for (const ref of refs.get(name) ?? []) ref.target = type
    refs.delete(name)
  }
  return [types.map(make), cutTypes.map(make)]
}

const text = (t: T.ResolvedType | null | undefined) => (t ? T.typeToString(t) : null)
const num = (n: number | null) => (n === null ? null : String(n))
const tried = (f: () => unknown) => {
  try {
    return f()
  } catch (e) {
    return { error: (e as Error).message }
  }
}

function typesFixture() {
  const [built, cutBuilt] = build()
  const cuts = cutBuilt.map((t) => [T.typeToString(t), T.canonicalKey(t), String(T.typeRegisters(t)), String(T.hostRegisters(t)), String(T.typeParts(t)), String(T.typeParts(t, new Map(), true)), text(T.hostIn(t)), text(T.enumIn(t))])
  const each = built.map((t) => {
    const u = T.unwrap(t)
    const row: Record<string, unknown> = {
      kind: t.kind,
      text: T.typeToString(t),
      compact: T.typeToString(t, { compact: true }),
      unwrapped: T.typeToString(u, { compact: true }),
      cut: T.typeToString(T.unwrapToCut(t), { compact: true }),
      key: tried(() => T.canonicalKey(t)),
      size: num(T.byteSize(t)),
      registers: num(T.typeRegisters(t)),
      hosts: num(T.hostRegisters(t)),
      parts: num(T.typeParts(t)),
      partsByValue: num(T.typeParts(t, new Map(), true)),
      wasm: tried(() => {
        const n = T.typeRegisters(t)
        return n > 5000 ? `${n} values` : T.wasmTypes(t).join(' ')
      }),
      memory: tried(() => {
        const n = T.typeRegisters(t)
        return n > 5000 ? `${n} values` : (T.memoryParts(t)?.map((p) => `${p.offset}:${T.typeToString(p.type)}`) ?? null)
      }),
      is: [T.isInteger, T.isSigned, T.isUnsigned, T.isFloat, T.isNumeric, T.isBool, T.isComptime, T.isOptional, T.isRowArray].map((f) => (f(t) ? '1' : '0')).join(''),
      bits: T.intBitWidth(t),
      primitiveSize: T.primitiveByteSize(t),
      arrayLength: num(T.arrayLength(t)),
      defaultArray: text(T.defaultArrayType(t)),
      optionalOf: text(T.optionalOf(t)),
      unwrapOptional: text(T.unwrapOptional(t)),
      tableRow: text(T.tableRow(t)),
      framedArray: text(T.framedArray(t)),
      pointeeArray: text(T.pointeeArray(t)),
      hostIn: text(T.hostIn(t)),
      plainHostIn: text(T.plainHostIn(t)),
      enumIn: T.enumIn(t) ? T.enumText(T.enumIn(t) as T.EnumRT) : null,
      offsets: ['ptr', 'len', 'x', 'y', 'n', 'value', 'b', 'd', 0, 1, 2, 3].map((f) => num(T.fieldByteOffset(t, f))).join(' '),
    }
    if (u.kind === 'array') {
      row.array = [T.isValueArray(u), T.isFixedSizes(u.sizes), num(T.totalElements(u.sizes)), (u.sizes ?? []).map((s) => (T.isFraming(s) ? '1' : '0')).join('')]
    }
    if (u.kind === 'enum') {
      const layout = T.enumLayout(u)
      row.enum = tried(() => ({
        layout: layout && [T.typeToString(layout.tag), layout.tagBytes, String(layout.size)],
        slots: T.enumSlots(u).join(' '),
        text: T.enumText(u),
        compact: T.enumText(u, { compact: true }),
        variants: u.variants.slice(0, 8).map((v, k) => [
          T.variantToString(v),
          T.variantToString(v, { compact: true }),
          T.variantSignature(v, 'E'),
          T.variantValues(v).join(' '),
          T.typeToString(T.variantStruct(u, k)),
        ]),
      }))
    }
    return row
  })
  const code = (r: T.AssignResult) => (r.compatible ? `${r.lossiness === 'lossless' ? 'L' : 'Y'}${r.reinterpret ? 1 : 0}` : '--')
  // By pair, target first: whether the two are equal, how one assigns to the
  // other, and how the two are shown apart where that is not as each is shown
  const equal = built.map((a) => built.map((b) => (T.typeEquals(a, b) ? '1' : '0')).join(''))
  const assign = built.map((a) => built.map((b) => code(T.typeAssignResult(a, b))).join(''))
  const assignable = built.map((a) => built.map((b) => (T.typeAssignable(a, b) ? '1' : '0')).join(''))
  const apart: [number, number, string, string][] = []
  built.forEach((a, i) => {
    built.forEach((b, j) => {
      const [sa, sb] = T.shownApart(a, b)
      if (sa !== T.typeToString(a) || sb !== T.typeToString(b)) apart.push([i, j, sa, sb])
    })
  })
  // A memo shared between counts, as the checker shares one
  const memo = new Map<T.ResolvedType, number>()
  const counted = new Map<T.ResolvedType, number>()
  const shared = built.map((t) => [String(T.typeRegisters(t, memo)), String(T.typeParts(t, counted)), String(T.typeParts(t, counted, true))])
  const names = prims as T.PrimitiveName[]
  const conversions = names.map((from) =>
    names.map((to) => (T.isWideningConversion(from, to) ? 'w' : T.isNarrowingConversion(from, to) ? 'n' : '-') + (T.isFloatIntConversion(from, to) ? 'f' : '-')).join(' '),
  )
  const ints = ['0', '1', '-1', '15', '16', '127', '128', '-128', '-129', '255', '256', '65535', '65536', '16777216', '16777217', '-16777217', '2147483647', '2147483648',
    '4294967295', '4294967296', '9007199254740992', '9007199254740993', '-9007199254740993', '18446744073709551615', '18446744073709551616',
    (2n ** 127n).toString(), (2n ** 128n - 1n).toString(), (2n ** 255n).toString(), (-(2n ** 255n)).toString(), (2n ** 256n).toString(), (2n ** 512n - 1n).toString(), (2n ** 512n).toString()]
  const fits = ints.map((v) => [...names.map((n) => T.primitive(n)), T.primitive('u8', 16), T.primitive('u32', 0), T.primitive('u64', 256)].map((p) => (T.comptimeIntFits(BigInt(v), p) ? '1' : '0')).join(''))
  const wasm = ['i32', 'i64', 'f32', 'f64', 'externref']
  const slots = wasm.flatMap((from) => wasm.map((to) => [from, to, tried(() => T.slotConversion(from, to))]))
  const keys = each.map((row) => row.key).filter((k): k is string => typeof k === 'string')
  return {
    defs, types, cutTypes, cuts, each, equal, assign, assignable, apart, shared, conversions, ints, fits, slots,
    watSafe: [...keys, 'a -> b', '-->', '[[]]', ''].map((k) => [k, T.watSafe(k)]),
    names: [...T.PRIMITIVE_NAMES],
    limits: [T.MAX_TYPE_PARTS, T.MAX_PARAM_REGISTERS, T.MAX_RESULT_REGISTERS, T.MAX_FUNCTION_REGISTERS, T.MAX_MODULE_GLOBALS, T.MAX_MODULE_IMPORTS, T.MAX_MODULE_EXPORTS],
  }
}

// === utils ===

const f64bits = (x: number) => {
  const view = new DataView(new ArrayBuffer(8))
  view.setFloat64(0, x)
  return view.getBigUint64(0).toString(16).padStart(16, '0')
}
const fromBits = (bits: bigint) => {
  const view = new DataView(new ArrayBuffer(8))
  view.setBigUint64(0, bits)
  return view.getFloat64(0)
}

// The decimals of a positive finite number, all of them
function exactDecimal(x: number): string {
  const raw = BigInt(`0x${f64bits(x)}`)
  const biased = Number(raw >> 52n)
  const k = (raw & ((1n << 52n) - 1n)) | (biased === 0 ? 0n : 1n << 52n)
  const p = (biased === 0 ? 1 : biased) - 1075
  if (p >= 0) return `${k << BigInt(p)}.0`
  const digits = (k * 5n ** BigInt(-p)).toString().padStart(-p + 1, '0')
  return `${digits.slice(0, digits.length + p)}.${digits.slice(digits.length + p)}`
}

function utilsFixture() {
  const next = rng(0x9e3779b97f4a7c15n)
  const numbers: number[] = [0, -0, 1, -1, 0.1, 0.5, 1.5, 123.456, 1e-5, 1e-6, 1.5e-6, 1e-7, 1.5e-7, 9.5e-7, 1e20, 1e21, 1e22, 123456789012345680000, 1.2345678901234568e21,
    999999999999999900000, 2 ** 53, 2 ** 53 + 2, 2 ** 31, 2 ** 32, 2 ** 64, 2 ** -1074, Number.MAX_VALUE, Number.MIN_VALUE, Number.EPSILON, Number.MAX_SAFE_INTEGER,
    Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 4.35, 0.000001234, 1 / 3, 2 / 3, 100, 1e3, 12345.678e-10, 5e-324, 1.7976931348623157e308]
  for (let e = -330; e <= 310; e += 1) numbers.push(Number(`1e${e}`), Number(`-9.999999999999999e${e}`), Number(`1.5e${e}`))
  for (let i = 0; i < 1500; i++) numbers.push(fromBits(next()))
  // Around the exponents where the form changes, and whole numbers of every size
  for (let i = 0; i < 1500; i++) {
    const bits = next()
    const exponent = 1023n + ((bits >> 52n) % 100n) - 30n
    numbers.push(fromBits((bits & 0x800fffffffffffffn) | (exponent << 52n)))
    numbers.push(Math.trunc(fromBits((bits & 0x000fffffffffffffn) | ((1023n + ((bits >> 52n) % 75n)) << 52n))))
    numbers.push(Number((bits % 1000000n).toString()) / 1000)
  }
  const jsNumber = numbers.map((x) => [f64bits(x), String(x)])

  // Decimals at, just past and just short of the midpoint of two f32s
  const decimals: string[] = ['1.0000000596046448', '-1.0000000596046448', '1.0000000596046447', '1.000000059604644775390625', '1.0000001788139343',
    '3.4028235677973366e38', '7.0064923216240854e-46', '0.1', '1.5', '1', '1.', '.5', '1e5', '1.5e', '1.5e+', '+1.5', '-0.0', '0.0', '1.5x', ' 1.5', '1.5 ', '1.5e400', '0.0e99999999999999999999999',
    '3.4028235677973367e38', '3.4028235677973366163753939545814014e38', '3.5e38', '1.0e39', '7.006492321624085e-46', '7.0064923216240853546186479164495807e-46', '1.0e-46', '0.7e-45',
    '340282356779733661637539395458142568448.0', '340282356779733661637539395458142568449.0', '340282356779733661637539395458142568447.9']
  const f32 = new DataView(new ArrayBuffer(4))
  for (let i = 0; i < 150; i++) {
    const bits = next()
    // Normal f32s mostly, and now and then a subnormal one or the largest
    const pick = Number(bits % 20n)
    const raw = pick === 0 ? Number((bits >> 8n) % 0x800000n) : pick === 1 ? 0x7f7fffff - Number((bits >> 8n) % 3n) : Number((bits >> 8n) % 0x7f000000n) + 0x00800000
    f32.setUint32(0, raw)
    const lo = f32.getFloat32(0)
    f32.setUint32(0, raw + 1)
    const hi = f32.getFloat32(0)
    const mid = (lo + (Number.isFinite(hi) ? hi : 2 ** 128)) / 2
    const exact = exactDecimal(mid)
    const [whole, frac] = exact.split('.')
    const sign = bits & 1n ? '-' : ''
    const shifted = (by: number) => {
      // The same digits with the point moved and an exponent written
      const all = whole + frac
      const point = Math.max(1, Math.min(all.length - 1, whole.length + by))
      return `${all.slice(0, point)}.${all.slice(point)}e${whole.length - point}`
    }
    decimals.push(`${sign}${exact}`, `${sign}${exact}1`, `${sign}${exact}000`, `${sign}${whole}.${frac.replace(/.$/, (c) => String((Number(c) + 9) % 10))}`)
    decimals.push(`${sign}${mid.toPrecision(17).includes('e') ? mid.toExponential(16) : mid.toPrecision(17)}`, mid.toExponential(20), mid.toExponential(30), shifted(-3), `${shifted(5)}`)
    if (!mid.toString().includes('e') && mid.toString().includes('.')) decimals.push(mid.toString(), `${mid.toString()}1`)
  }
  const decimalF32 = decimals.map((d) => {
    const r = U.decimalF32(d)
    return [d, r === undefined ? null : f64bits(r)]
  })

  const bigs: bigint[] = [0n, 1n, -1n, 127n, 128n, -128n, 255n, 256n, 65535n, 65536n, -32769n, 2n ** 31n, 2n ** 32n - 1n, 2n ** 32n, -(2n ** 31n) - 1n, 2n ** 53n, 2n ** 53n + 1n, 2n ** 53n + 3n,
    -(2n ** 53n) - 1n, 2n ** 63n, 2n ** 64n - 1n, 2n ** 64n, 2n ** 64n + 1n, -(2n ** 63n), -(2n ** 64n) - 5n, 2n ** 127n, -(2n ** 127n), 2n ** 128n - 1n, 2n ** 255n, 2n ** 256n - 1n,
    -(2n ** 255n), 2n ** 511n, 2n ** 512n - 1n, -(2n ** 511n), 2n ** 600n + 12345n, -(2n ** 600n) - 12345n, 2n ** 1023n, 2n ** 1024n, -(2n ** 1024n), 2n ** 1024n - 2n ** 970n, 2n ** 1024n - 2n ** 970n - 1n]
  for (let i = 0; i < 60; i++) {
    let v = 0n
    for (let j = 0; j <= i % 10; j++) v = (v << 64n) | next()
    bigs.push(i % 2 ? -v : v, v >> BigInt(i))
  }
  const intTypes = ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'i64', 'u64', 'i128', 'u128', 'i256', 'u256', 'i512', 'u512', 'bool', 'f32', 'unknown']
  const hex = (bytes: Uint8Array | null) => (bytes === null ? null : U.bytesToHex(bytes))
  const serializeInt = bigs.map((v) => [v.toString(), f64bits(Number(v)), BigInt.asUintN(64, v).toString(), intTypes.map((t) => hex(U.serializeInt(v, t)))])

  const floats = [0, -0, 1, -1, 1.5, 0.1, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 3.4028235677973366e38, 1e-46, 16777217, Number.MAX_VALUE, Number.MIN_VALUE, 2 ** -150, 1.0000000596046448]
  for (let i = 0; i < 40; i++) floats.push(fromBits(next()))
  const serializeFloat = floats.map((x) => [f64bits(x), hex(U.serializeFloat(x, 'f32')), hex(U.serializeFloat(x, 'f64')), hex(U.serializeF64(x)), hex(U.serializeFloat(x, 'i32')), f64bits(U.f32Of({ value: x })), f64bits(U.f32Of({ value: x, f32: 2.5 }))])

  const int32s = [0, -0, 1, -1, 1.9, -1.9, 255, 256, 2 ** 31, 2 ** 31 - 1, -(2 ** 31), -(2 ** 31) - 1, 2 ** 32, 2 ** 32 + 5, -(2 ** 32) - 5, 2 ** 53, 1e21, -1e21, 1e300, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 0.5, -0.5, 4294967295.9]
  for (let i = 0; i < 60; i++) int32s.push(fromBits(next()), Number(BigInt.asIntN(40, next())))
  const toInt32 = int32s.map((x) => [f64bits(x), x | 0, x >>> 0, hex(U.serializeI32(x))])

  const lebs = [0, 1, 127, 128, 255, 300, 16383, 16384, 1000000, 2 ** 31 - 1, 2 ** 31, 2 ** 32 - 1]
  const leb128 = lebs.map((n) => {
    const bytes = U.encodeLEB128(n)
    const back = U.decodeLEB128(bytes)
    return [n, hex(bytes), back.value, back.bytesRead]
  })
  const lebBytes = ['', '80', '8080', 'ff7f', 'ffffffff0f', 'ffffffff7f', 'ffffffffff7f', '808080808001', '99ac0277']
  const decode = lebBytes.flatMap((h) => [0, 1].map((offset) => {
    const back = U.decodeLEB128(U.hexToBytes(h), offset)
    return [h, offset, back.value, back.bytesRead]
  }))
  const hexes = ['', '00', 'ff', '0123456789abcdef', 'ABCDEF', 'abc', 'zz', 'g1', '0x10', 'éé', ' 1', '1 ']
  const hexToBytes = hexes.map((h) => [h, hex(U.hexToBytes(h))])
  return { jsNumber, decimalF32, serializeInt, intTypes, serializeFloat, toInt32, leb128, decode, hexToBytes }
}

// === wide-int ===

function wideFixture() {
  const ops = ['add', 'sub', 'mul', 'and', 'or', 'xor', 'shl', 'shr_u', 'shr_s', 'rotl', 'rotr', 'eq', 'ne', 'lt_u', 'lt_s', 'gt_u', 'gt_s', 'le_u', 'le_s', 'ge_u', 'ge_s',
    'min_u', 'min_s', 'max_u', 'max_s', 'not', 'neg', 'abs', 'store', 'sext_4', 'sext_8']
  const wats = [
    ...[1, 2, 3].flatMap((n) => ops.map((op) => `(call $__w${n}_${op})`)),
    [2, 4, 8].map((n) => ops.map((op) => `(call $__w${n}_${op} (local.get $a))`).join('\n')).join('\n'),
    '(module (func $f (call $__w2_abs (local.get $x0) (local.get $x1)) (call $__w2_max_s) (call $__w2_abs)))',
    '(func $__w2_addX) $__w_add $__w2_ $__w2 (call $__mul_hi) $__w$__w3_neg) $__w4_rotl$__w4_rotr',
    '(i64.const 0)',
    '',
  ]
  return wats.map((wat) => [wat, wideHelpersFor(wat)])
}

await out('types.json', typesFixture())
await out('utils.json', utilsFixture())
await out('wide_int.json', wideFixture())
