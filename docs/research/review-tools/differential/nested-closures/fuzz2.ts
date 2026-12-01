// Random programs with nested functions, compiled by the compiler under test
// and evaluated as JavaScript closures (by reference). Any difference in the
// result of run(p0, p1) is reported with the program.
// WT: the encantis checkout under test. Failing programs go to $OUT (default fuzz-fails/).
const WT = process.env.WT ?? '.'
const OUTD = process.env.OUT ?? 'fuzz-fails'
const { parse } = await import(`${WT}/packages/compiler/parser`)
const { typecheck } = await import(`${WT}/packages/compiler/checker`)
const { moduleToWat } = await import(`${WT}/packages/compiler/codegen`)
const { wasmOfWat } = await import(`${WT}/packages/compiler/test-utils`)
import { writeFileSync, mkdirSync } from 'node:fs'

let seed = Number(process.env.SEED ?? 1)
function rnd(n: number): number {
  // xorshift32
  seed ^= seed << 13
  seed >>>= 0
  seed ^= seed >>> 17
  seed ^= seed << 5
  seed >>>= 0
  return seed % n
}
function pick<T>(xs: T[]): T {
  return xs[rnd(xs.length)]
}

type Fn = { name: string; params: string[]; depth: number }
type Scope = { vars: string[]; writable: string[]; fns: Fn[] }

// Each generator returns [encantis, js]
function genExpr(s: Scope, depth: number): [string, string] {
  const r = rnd(depth > 2 ? 3 : 10)
  if (r === 0) {
    const c = rnd(20)
    return [`${c}`, `${c}`]
  }
  if (r === 1 || r === 2) {
    const v = pick(s.vars)
    return [v, v]
  }
  if (r <= 5 && s.fns.length > 0) {
    const f = pick(s.fns)
    const args = f.params.map(() => genExpr(s, depth + 1))
    return [`${f.name}(${args.map((a) => a[0]).join(', ')})`, `${f.name}(${args.map((a) => a[1]).join(', ')})`]
  }
  const ones = s.fns.filter((f) => f.params.length === 1)
  if (process.env.GEN && r === 7 && ones.length > 0 && rnd(2) === 0) {
    const f = pick(ones)
    const [a, ja] = genExpr(s, depth + 1)
    if (rnd(2) === 0) return [`gapply(${f.name}, ${a})`, `gapply(${f.name}, ${ja})`]
    const g = pick(ones)
    return [`gtwice(${f.name}, ${g.name}, ${a})`, `gtwice(${f.name}, ${g.name}, ${ja})`]
  }
  if (r === 6) {
    const [c1, j1] = genExpr(s, depth + 1)
    const [c2, j2] = genExpr(s, depth + 1)
    const [t1, tj1] = genExpr(s, depth + 1)
    const [e1, ej1] = genExpr(s, depth + 1)
    const typed = (x: string) => (/^\d+$/.test(x) ? `${x}:u32` : x)
    return [`(if ${c1} < ${c2} { ${typed(t1)} } else { ${typed(e1)} })`, `((${j1}) < (${j2}) ? (${tj1}) : (${ej1}))`]
  }
  let op = pick(['+', '-', '*', '^'])
  const [a, ja] = genExpr(s, depth + 1)
  const [b, jb] = genExpr(s, depth + 1)
  // A difference of two constants is worked out exactly (it may be negative)
  if (op === '-' && /^[\d() +*^]*$/.test(a + b)) op = '+'
  const js = op === '*' ? `(Math.imul(${ja}, ${jb}) >>> 0)` : op === '^' ? `(((${ja}) ^ (${jb})) >>> 0)` : `(((${ja}) ${op} (${jb})) >>> 0)`
  return [`(${a} ${op} ${b})`, js]
}

let stmtCounter = 0
const MASK = new Set((process.env.MASK ?? '').split(',').filter(Boolean).map(Number))
function genStmt(s: Scope, ind: string, depth: number): [string, string] {
  const id = stmtCounter++
  const out = genStmt0(s, ind, depth)
  if (MASK.has(id)) return [`${ind}v0 = v0\n`, `${ind}v0 = v0;\n`]
  return out
}
function genStmt0(s: Scope, ind: string, depth: number): [string, string] {
  const r = rnd(depth > 1 ? 6 : 11)
  if (r <= 2 && s.writable.length > 0) {
    const v = pick(s.writable)
    const [e, je] = genExpr(s, 0)
    return [`${ind}${v} = ${e}\n`, `${ind}${v} = ${je};\n`]
  }
  if (r <= 4 && s.writable.length > 0) {
    const v = pick(s.writable)
    const op = pick(['+', '-', '*', '^'])
    const [e, je] = genExpr(s, 0)
    const js = op === '*' ? `${v} = Math.imul(${v}, ${je}) >>> 0` : `${v} = ((${v}) ${op} (${je})) >>> 0`
    return [`${ind}${v} ${op}= ${e}\n`, `${ind}${js};\n`]
  }
  if (r === 5 && s.fns.length > 0) {
    const f = pick(s.fns)
    const args = f.params.map(() => genExpr(s, 1))
    return [`${ind}${f.name}(${args.map((a) => a[0]).join(', ')})\n`, `${ind}${f.name}(${args.map((a) => a[1]).join(', ')});\n`]
  }
  if (r === 6) {
    const [c1, j1] = genExpr(s, 1)
    const [c2, j2] = genExpr(s, 1)
    const [b, jb] = genStmt(s, `${ind}  `, depth + 1)
    return [`${ind}if ${c1} < ${c2} {\n${b}${ind}}\n`, `${ind}if ((${j1}) < (${j2})) {\n${jb}${ind}}\n`]
  }
  if (r === 7) {
    const [b, jb] = genStmt(s, `${ind}  `, depth + 1)
    const [b2, jb2] = genStmt(s, `${ind}  `, depth + 1)
    return [`${ind}for k${depth} in 3 {\n${b}${b2}${ind}}\n`, `${ind}for (let k${depth} = 0; k${depth} < 3; k${depth}++) {\n${jb}${jb2}${ind}}\n`]
  }
  if (r === 10 || depth > 1) {
    const [e, je] = genExpr(s, 0)
    const w = pick(s.writable)
    return [`${ind}${w} = ${e}\n`, `${ind}${w} = ${je};\n`]
  }
  return genExtra(s, ind, depth)
}

let bindCounter = 0
// elif let chains over cells, signed count loops over sc, writes of sc
function narrowRead(s: Scope, v: string, ind: string): [string, string] {
  const w = pick(s.writable.filter((x) => x !== v).concat(['v0']))
  return [`${ind}${w} = ${w} + buf[${v}]\n`, `${ind}${w} = (${w} + (${v} < 4 ? BUF[${v}] : (UNSOUND.push('${v}'), 0))) >>> 0;\n`]
}

function genExtra(s: Scope, ind: string, depth: number): [string, string] {
  const r = rnd(process.env.NARROW ? 6 : 4)
  if (r >= 4) {
    const v = pick(s.writable)
    const [a, ja] = genStmt(s, `${ind}  `, depth + 1)
    const [rd, jrd] = narrowRead(s, v, `${ind}  `)
    if (r === 4) {
      const [c, jc] = genExpr(s, 1)
      if (rnd(2) === 0) return [`${ind}if ${v} < 4 {\n${a}${rd}${ind}}\n`, `${ind}if (${v} < 4) {\n${ja}${jrd}${ind}}\n`]
      return [`${ind}if ${v} < 4 && ${c} < 9 {\n${a}${rd}${ind}}\n`, `${ind}if (${v} < 4 && (${jc}) < 9) {\n${ja}${jrd}${ind}}\n`]
    }
    const b = `e${bindCounter++}`
    const [ix, jix] = genExpr(s, 1)
    const [t, jt] = genStmt(s, `${ind}  `, depth + 1)
    const [e2, je2] = genStmt(s, `${ind}  `, depth + 1)
    const [rd2, jrd2] = narrowRead(s, v, `${ind}  `)
    return [`${ind}if ${v} >= 4 {\n${t}${ind}} elif let ${b} = cells[(${ix}) % 6 + p1 - p1] {\n${a}${rd}${ind}} else {\n${e2}${rd2}${ind}}\n`,
      `${ind}if (${v} >= 4) {\n${jt}${ind}} else { const ix_${b} = (((${jix}) >>> 0) % 6 + p1 - p1) >>> 0; if (ix_${b} < 4) { let ${b} = CELLS[ix_${b}];\n${ja}${jrd}${ind}} else {\n${je2}${jrd2}${ind}} }\n`]
  }
  if (r === 0) {
    const [e, je] = genExpr(s, 1)
    return [`${ind}sc = ((${e}) % 5) as i32 - 2\n`, `${ind}sc = (((${je}) % 5) - 2) | 0;\n`]
  }
  if (r === 1) {
    const k = `q${bindCounter++}`
    const [b, jb] = genStmt(s, `${ind}  `, depth + 1)
    const [b2, jb2] = genStmt(s, `${ind}  `, depth + 1)
    const cnt = `cnt_${k}`
    return [`${ind}for ${k} in sc {\n${b}${b2}${ind}}\n`,
      `${ind}{ const ${cnt} = sc | 0; if (${cnt} >= 0) for (let ${k} = 0; ${k} < ${cnt}; ${k}++) {\n${jb}${jb2}${ind}} }\n`]
  }
  // if c1 < c2 { } elif let b = cells[e] { } [elif let b2 = cells[e2] { }] [else { }]
  const [c1, j1] = genExpr(s, 1)
  const [c2, j2] = genExpr(s, 1)
  const [t, jt] = genStmt(s, `${ind}  `, depth + 1)
  let code = `${ind}if ${c1} < ${c2} {\n${t}${ind}}`
  let js = `${ind}if ((${j1}) < (${j2})) {\n${jt}${ind}}`
  const arms = 1 + rnd(2)
  for (let a = 0; a < arms; a++) {
    const b = `e${bindCounter++}`
    const [ix, jix] = genExpr(s, 1)
    const inner: Scope = { vars: [...s.vars, b], writable: [...s.writable, b], fns: s.fns }
    const [bs, jbs] = genStmt(inner, `${ind}  `, depth + 1)
    const [bs2, jbs2] = genStmt(inner, `${ind}  `, depth + 1)
    const w = pick(s.writable)
    code += ` elif let ${b} = cells[(${ix}) % 6 + p1 - p1] {\n${bs}${bs2}${ind}  ${w} = ${w} + ${b}\n${ind}}`
    js += ` else { const ix_${b} = (((${jix}) >>> 0) % 6 + p1 - p1) >>> 0; if (ix_${b} < 4) { let ${b} = CELLS[ix_${b}];\n${jbs}${jbs2}${ind}  ${w} = (${w} + ${b}) >>> 0;\n${ind}}`
  }
  let closes = '}'.repeat(arms)
  if (rnd(2) === 0) {
    const [e, je] = genStmt(s, `${ind}  `, depth + 1)
    code += ` else {\n${e}${ind}}`
    js += ` else {\n${je}${ind}}`
  }
  return [`${code}\n`, `${js}${closes}\n`]
}

let fnCounter = 0
function genFunc(s: Scope, ind: string, level: number): [string, string, Fn] {
  const name = `f${fnCounter++}`
  const np = 1 + rnd(2)
  const params = Array.from({ length: np }, (_, i) => `${name}_a${i}`)
  const local = `${name}_l`
  const inner: Scope = { vars: [...s.vars, ...params, local], writable: [...s.writable, local], fns: [...s.fns] }
  let body = `${ind}  let ${local}: u32 = ${rnd(9)}\n`
  let jbody = `${ind}  let ${local} = ${rnd(9) >>> 0};\n`
  // keep both sides with the same constant
  const c0 = /= (\d+)\n$/.exec(body)![1]
  jbody = `${ind}  let ${local} = ${c0};\n`
  if (level < 2 && rnd(3) === 0) {
    const [c, j, f] = genFunc(inner, `${ind}  `, level + 1)
    body += c
    jbody += j
    inner.fns.push(f)
  }
  let deferred = ''
  if (process.env.DEFER && rnd(3) === 0) {
    const [c, j] = genStmt(inner, `${ind}    `, 2)
    body += `${ind}  defer if true {\n${c}${ind}  }\n`
    jbody += `${ind}  try {\n`
    deferred = `${ind}  } finally {\n${j}${ind}  }\n`
  }
  const n = 1 + rnd(3)
  for (let i = 0; i < n; i++) {
    const [c, j] = genStmt(inner, `${ind}  `, 0)
    body += c
    jbody += j
    if (process.env.REC && rnd(4) === 0) {
      const extra = params.slice(1).map(() => genExpr(inner, 2))
      const ca = [`${params[0]} + 1`, ...extra.map((x) => x[0])].join(', ')
      const ja = [`(${params[0]} + 1) >>> 0`, ...extra.map((x) => x[1])].join(', ')
      body += `${ind}  if ${params[0]} < 3 {\n${ind}    ${local} = ${local} + ${name}(${ca})\n${ind}  }\n`
      jbody += `${ind}  if (${params[0]} < 3) {\n${ind}    ${local} = (${local} + ${name}(${ja})) >>> 0;\n${ind}  }\n`
    }
  }
  const [e, je] = genExpr(inner, 0)
  body += `${ind}  return ${e}\n`
  jbody += `${ind}  return ${je};\n${deferred}`
  const sig = params.map((p) => `${p}: u32`).join(', ')
  const code = `${ind}func ${name}(${sig}) -> u32 {\n${body}${ind}}\n`
  const js = `${ind}function ${name}(${params.join(', ')}) {\n${jbody}${ind}}\n`
  return [code, js, { name, params, depth: level }]
}

function genProgram(): { src: string; js: string } {
  fnCounter = 0
  bindCounter = 0
  stmtCounter = 0
  const vars = ['v0', 'v1', 'v2']
  const s: Scope = { vars: ['p0', 'p1', ...vars], writable: ['p0', 'p1', ...vars], fns: [] }
  let body = '  let sc: i32 = 1\n'
  let jbody = '  let sc = 1;\n'
  for (const v of vars) {
    const c = rnd(10)
    body += `  let ${v}: u32 = ${c}\n`
    jbody += `  let ${v} = ${c};\n`
  }
  const nf = 1 + rnd(4)
  for (let i = 0; i < nf; i++) {
    const [c, j, f] = genFunc(s, '  ', 0)
    body += c
    jbody += j
    s.fns.push(f)
    const ns = rnd(3)
    for (let k = 0; k < ns; k++) {
      const [c2, j2] = genStmt(s, '  ', 0)
      body += c2
      jbody += j2
    }
  }
  const ns = 2 + rnd(3)
  for (let k = 0; k < ns; k++) {
    const [c2, j2] = genStmt(s, '  ', 0)
    body += c2
    jbody += j2
  }
  const [e, je] = genExpr(s, 0)
  body += `  return ${e} + (sc + 2) as u32 * 17 + v0 * 3 + v1 * 5 + v2 * 7 + p0 * 11 + p1 * 13\n`
  jbody += `  return (((${je}) + Math.imul((sc + 2) >>> 0, 17) + Math.imul(v0, 3) + Math.imul(v1, 5) + Math.imul(v2, 7) + Math.imul(p0, 11) + Math.imul(p1, 13)) >>> 0);\n`
  const prelude = `func gapply(comptime f: (u32) -> u32, x: u32) -> u32 {
  let ga_t: u32 = x
  func gh(y: u32) -> u32 {
    ga_t += 1
    return f(y + ga_t)
  }
  return gh(x) ^ f(ga_t)
}
func gtwice(comptime f: (u32) -> u32, comptime g: (u32) -> u32, x: u32) -> u32 => g(f(x)) + gapply(f, x)
`
  const jprelude = `function gapply(f, x) { let ga_t = x; function gh(y) { ga_t = (ga_t + 1) >>> 0; return f((y + ga_t) >>> 0) } return (gh(x) ^ f(ga_t)) >>> 0 }
function gtwice(f, g, x) { return (g(f(x)) + gapply(f, x)) >>> 0 }
`
  const pre = process.env.CLASH ? prelude.replaceAll('ga_t', 'v1') : prelude
  const src = `data cells = [5:u32, 9, 2, 7]\ndata buf = [100:u32, 200, 300, 400]\n${process.env.GEN ? pre : ''}export func run(p0: u32, p1: u32) -> u32 {\n${body}}\n`
  const js = `(function () {\nconst CELLS = [5, 9, 2, 7];\nconst BUF = [100, 200, 300, 400];\n${jprelude}return function run(p0, p1) {\n${jbody}}})()`
  return { src, js }
}

const N = Number(process.env.N ?? 200)
let ok = 0
let skipped = 0
const fails: string[] = []
mkdirSync(OUTD, { recursive: true })
for (let t = 0; t < N; t++) {
  const startSeed = seed
  const { src, js } = genProgram()
  if (process.env.DUMP) writeFileSync(`fuzz-dump-${t}.ents`, src)
  const parsed = parse(src)
  if (parsed.errors.length) {
    fails.push(`seed ${startSeed}: parse ${parsed.errors[0].message}`)
    continue
  }
  const check = typecheck(parsed.module, { includeTests: false })
  if (check.errors.length) {
    skipped++
    if (process.env.SHOWSKIP) console.log(`skip seed ${startSeed}: ${check.errors.map((e: { message: string }) => e.message).join(' | ')}\n${src}`)
    continue
  }
  let inst: WebAssembly.Instance
  try {
    const wat = moduleToWat(parsed.module, check)
    const bytes = await wasmOfWat(wat)
    inst = await WebAssembly.instantiate(await WebAssembly.compile(bytes))
  } catch (e) {
    fails.push(`seed ${startSeed}: build ${(e as Error).message.slice(0, 300)}`)
    writeFileSync(`${OUTD}/build-${startSeed}.ents`, src)
    continue
  }
  const UNSOUND: string[] = []
  const jsRun = eval(js) as (a: number, b: number) => number
  let bad = false
  for (const [a, b] of [[0, 0], [1, 2], [7, 3], [100, 4000000000]]) {
    const w = ((inst.exports.run as (a: number, b: number) => number)(a, b)) >>> 0
    const j = jsRun(a, b) >>> 0
    if (UNSOUND.length) {
      fails.push(`seed ${startSeed}: run(${a}, ${b}) unchecked read of buf[${UNSOUND[0]}] out of range`)
      writeFileSync(`${OUTD}/unsound-${startSeed}.ents`, `${src}\n/* JS:\n${js}\n*/\n`)
      bad = true
      break
    }
    if (w !== j) {
      fails.push(`seed ${startSeed}: run(${a}, ${b}) wasm ${w} js ${j}`)
      writeFileSync(`${OUTD}/diff-${startSeed}.ents`, `${src}\n/* JS:\n${js}\n*/\n`)
      bad = true
      break
    }
  }
  if (!bad) ok++
}
if (process.env.ONE) { const src = genProgram; }
console.log(`stmts ${stmtCounter} ok ${ok}, skipped (check errors) ${skipped}, fails ${fails.length}`)
for (const f of fails.slice(0, 20)) console.log(f)
