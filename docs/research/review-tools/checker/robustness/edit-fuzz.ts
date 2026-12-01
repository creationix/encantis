// usage: bun fuzz.ts <rounds> <file.ents>...
// Random small edits of generic sources (swap two identifiers, drop an argument, change a type name, delete a
// line, duplicate a call). Whatever still parses must check without throwing; what checks without errors must
// compile without throwing and validate; buildMeta and hover must not throw. Reports each distinct failure once.
import { readFileSync } from 'node:fs'
// ENC_HEAD in the environment: the encantis checkout under test
const HEAD = process.env.ENC_HEAD ?? '.'
const { parse } = await import(`${HEAD}/packages/compiler/parser.ts`)
const { typecheck } = await import(`${HEAD}/packages/compiler/checker.ts`)
const { moduleToWat } = await import(`${HEAD}/packages/compiler/codegen.ts`)
const { buildMeta } = await import(`${HEAD}/packages/compiler/meta.ts`)
const q = await import(`${HEAD}/packages/compiler/queries.ts`)
const wabt = (await import(`${HEAD}/node_modules/wabt/index.js`)).default
const w = await wabt()
const rounds = Number(process.argv[2])
let seed = 12345
const rnd = (n: number) => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed % n }
const TYPES = ['u8', 'u16', 'u32', 'u64', 'i8', 'i32', 'i64', 'f32', 'f64', 'bool', 'Pt', '[]u8', '*u32', '(u8, u64)', 'T', 'Vec(T)', 'Vec(u32)', 'Pair(u8, u16)', 'Pair(T, T)', 'Vec', '*Vec(u8)', 'Nope(u8)']
const seen = new Map<string, string>()
let parsed = 0, checked = 0, clean = 0, built = 0, invalid = 0
const report = (kind: string, msg: string, src: string) => { const key = kind + ': ' + msg.replace(/\d+/g, 'N').slice(0, 140); if (!seen.has(key)) { seen.set(key, src); console.log(`${kind}: ${msg.slice(0, 220)}`) } }
for (const file of process.argv.slice(3)) {
  const orig = readFileSync(file, 'utf8').split('\n').filter((l) => !l.startsWith('//')).join('\n')
  for (let r = 0; r < rounds; r++) {
    let src = orig
    for (let edits = 1 + rnd(2); edits > 0; edits--) {
      const idents = [...src.matchAll(/[A-Za-z_][A-Za-z0-9_]*/g)]
      const kind = rnd(6)
      if (kind === 0 && idents.length > 2) { const a = idents[rnd(idents.length)], b = idents[rnd(idents.length)]; if (a.index! < b.index!) src = src.slice(0, a.index!) + b[0] + src.slice(a.index! + a[0].length, b.index!) + a[0] + src.slice(b.index! + b[0].length) }
      else if (kind === 1) { const args = [...src.matchAll(/, [^,()\n]+(?=[,)])/g)]; if (args.length) { const a = args[rnd(args.length)]; src = src.slice(0, a.index!) + src.slice(a.index! + a[0].length) } }
      else if (kind === 2) { const ts = [...src.matchAll(/\b(u8|u16|u32|u64|i32|i64|f32|f64|bool|Pt|T)\b/g)]; if (ts.length) { const a = ts[rnd(ts.length)]; src = src.slice(0, a.index!) + TYPES[rnd(TYPES.length)] + src.slice(a.index! + a[0].length) } }
      else if (kind === 3) { const lines = src.split('\n'); lines.splice(rnd(lines.length), 1); src = lines.join('\n') }
      else if (kind === 4) { const calls = [...src.matchAll(/[a-z_][a-z0-9_]*\([^()\n]*\)/g)]; if (calls.length) { const a = calls[rnd(calls.length)], b = calls[rnd(calls.length)]; src = src.slice(0, a.index!) + b[0] + src.slice(a.index! + a[0].length) } }
      else { const ops = [...src.matchAll(/ (\+|-|\*|<|>|==|\+=) /g)]; const OPS = ['+', '-', '*', '<', '>', '==', '&', '<<', '&&', '%']; if (ops.length) { const a = ops[rnd(ops.length)]; src = src.slice(0, a.index!) + ` ${OPS[rnd(OPS.length)]} ` + src.slice(a.index! + a[0].length) } }
    }
    let p: any
    try { p = parse(src) } catch (e: any) { report('PARSE THROW', String(e.message).split('\n')[0], src); continue }
    if (p.errors?.length || !p.module) continue
    parsed++
    let c: any
    try { c = typecheck(p.module, { source: src }) } catch (e: any) { report('CHECK THROW', String(e.message).split('\n')[0] + ' @ ' + String(e.stack).split('\n')[1]?.trim(), src); continue }
    checked++
    for (const e of [...c.errors, ...c.warnings]) if (!(e.offset >= 0 && e.offset <= src.length)) report('DIAGNOSTIC OUTSIDE SOURCE', `${e.offset} ${e.message}`, src)
    try { buildMeta(p.module, src) } catch (e: any) { report('META THROW', String(e.message).split('\n')[0] + ' @ ' + String(e.stack).split('\n')[1]?.trim(), src) }
    try { for (let o = 0; o < src.length; o += 7) { q.hover(src, p.module, c, o); q.gotoDefinition(src, p.module, c, o); q.signatureHelp(src, p.module, c, o) } } catch (e: any) { report('QUERY THROW', String(e.message).split('\n')[0], src) }
    if (c.errors.length) continue
    clean++
    // without tests, as compile does
    const c2 = typecheck(p.module, { includeTests: false })
    if (c2.errors.length) continue
    let wat: string
    try { wat = moduleToWat(p.module, c2) } catch (e: any) { report('CODEGEN THROW', String(e.message).split('\n')[0].replace(/offset \d+/, 'offset N'), src); continue }
    try { const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true }); try { m.validate(); built++ } finally { m.destroy() } } catch (e: any) { invalid++; report('INVALID WASM', String(e.message).split('\n').slice(1, 3).join(' / ').replace(/x\.wat:\d+:\d+/, 'x.wat'), src) }
  }
}
console.log(`parsed ${parsed}, checked ${checked}, no errors ${clean}, valid wasm ${built}, invalid ${invalid}; distinct failures ${seen.size}`)
import { writeFileSync, mkdirSync } from 'node:fs'
mkdirSync('fuzz-out', { recursive: true })
let i = 0
for (const [k, src] of seen) writeFileSync(`fuzz-out/f${i++}.ents`, `// ${k}\n${src}`)
