// bun wabtprobe.mjs : binary search max depth wabt reads for each nesting pattern
// HEAD in the environment: an encantis checkout (bun install done) for wabt and nestingOf
import { resolve } from 'node:path'
const HEAD = resolve(process.env.HEAD ?? '.')
const wabt = (await import(`${HEAD}/node_modules/wabt/index.js`)).default
const { nestingOf } = await import(`${HEAD}/packages/compiler/codegen.ts`)
const w = await wabt()
function ok(wat) {
  let m
  try { m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true }); m.validate(); m.toBinary({}); m.destroy(); return true } catch (e) { try { m?.destroy() } catch {} return false }
}
const mod = (body, sig = '(param $a i32) (result i32)') => `(module (func $f ${sig} ${body}) (export "f" (func $f)))`
const pats = {
  add: (n) => mod('(i32.add '.repeat(n) + '(local.get $a)' + ' (local.get $a))'.repeat(n)),
  addLeft: (n) => mod('(i32.add '.repeat(n) + '(local.get $a)' + ' (local.get $a))'.repeat(n)),
  addRight: (n) => mod('(i32.add (local.get $a) '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  eqz: (n) => mod('(i32.eqz '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  call: (n) => mod('(call $f '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  f64add: (n) => mod('(f64.add '.repeat(n) + '(f64.const 1)' + ' (f64.const 2))'.repeat(n), '(param $a i32) (result f64)'),
  select: (n) => mod('(select '.repeat(n) + '(local.get $a)' + ' (local.get $a) (local.get $a))'.repeat(n)),
  teeA: (n) => mod('(local.tee $a '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  load: (n) => `(module (memory 1) (func $f (param $a i32) (result i32) ${'(i32.load '.repeat(n) + '(local.get $a)' + ')'.repeat(n)}))`,
  ifElse: (n) => mod('(if (result i32) (local.get $a) (then (i32.const 1)) (else '.repeat(n) + '(i32.const 0)' + '))'.repeat(n)),
  ifThen: (n) => mod('(if (result i32) (local.get $a) (then '.repeat(n) + '(i32.const 0)' + ') (else (i32.const 1)))'.repeat(n)),
  ifCond: (n) => mod('(if (result i32) '.repeat(n) + '(local.get $a)' + ' (then (i32.const 1)) (else (i32.const 0)))'.repeat(n)),
  block: (n) => mod('(block (result i32) '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  blockLabel: (n) => mod(Array.from({length:n},(_, i)=>`(block $b${i} (result i32) `).join('') + '(br $b0 (local.get $a))' + ')'.repeat(n)),
  blockLabelSame: (n) => mod('(block $b (result i32) '.repeat(n) + '(br $b (local.get $a))' + ')'.repeat(n)),
  loop: (n) => mod('(loop (result i32) '.repeat(n) + '(local.get $a)' + ')'.repeat(n)),
  brif: (n) => mod('(block $b (result i32) ' + '(i32.add '.repeat(n) + '(local.get $a)' + ' (local.get $a))'.repeat(n) + ')'),
  whileLike: (n) => mod(Array.from({length:n},(_, i)=>`(block $br${i} (loop $c${i} (br_if $br${i} (i32.eqz (local.get $a))) `).join('') + '(nop)' + Array.from({length:n},(_, i)=>`(br $c${n-1-i})))`).join('') + ' (local.get $a)'),
}
const which = process.argv.slice(2)
for (const [k, g] of Object.entries(pats)) {
  if (which.length && !which.includes(k)) continue
  let lo = 1, hi = 4000
  if (!ok(g(lo))) { console.log(k, 'fails at 1'); continue }
  while (lo + 1 < hi) { const m = (lo + hi) >> 1; if (ok(g(m))) lo = m; else hi = m }
  console.log(k, 'max', lo, 'nestingOf(max)=', nestingOf(g(lo)), 'nestingOf(max+1)=', nestingOf(g(lo + 1)))
}
