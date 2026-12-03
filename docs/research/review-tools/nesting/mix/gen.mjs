// bun gen.mjs seed out.wat : a random path of nesting steps, as long as the model allows (<= 7000), in one function
// HEAD in the environment: the encantis checkout whose nestingOf (packages/compiler/codegen.ts) is the model.
import { writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
const { nestingOf } = await import(resolve(process.env.HEAD ?? '.', 'packages/compiler/codegen.ts'))
const seed = Number(process.argv[2])
let s = (seed * 2654435761) >>> 0 || 1
const R = () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296 }
const pick = (a) => a[Math.floor(R() * a.length)]
// each step: [open, close] around the inner part; inner is i32
const steps = {
  plain: ['(i32.add (local.get $a) ', ')'],
  plainL: ['(i32.add ', ' (local.get $a))'],
  eqz: ['(i32.eqz ', ')'],
  ifCond: ['(if (result i32) ', ' (then (i32.const 1)) (else (i32.const 0)))'],
  ifThen: ['(if (result i32) (local.get $a) (then ', ') (else (i32.const 0)))'],
  ifElse: ['(if (result i32) (local.get $a) (then (i32.const 1)) (else ', '))'],
  block: ['(block (result i32) ', ')'],
  blockL: ['(block $l (result i32) (br_if $l (i32.const 7) (local.get $a)) (drop) ', ')'],
  loop: ['(loop (result i32) ', ')'],
  call: ['(call $g (local.get $a) ', ')'],
  select: ['(select (local.get $a) ', ' (local.get $a))'],
  tee: ['(local.tee $a ', ')'],
  store: ['(block (result i32) (i32.store (local.get $a) ', ') (local.get $a))'],
  brif: ['(block $b (result i32) (br_if $b (local.get $a) ', '))'],
}
const unitLen = 1 + Math.floor(R() * 5)
const unit = Array.from({ length: unitLen }, () => pick(Object.keys(steps)))
const leaf = R() < 0.4 ? pick(['(i32.trunc_f64_s (f64.const 1.5))', '(i32.trunc_f32_s (f32.const 0.10000000149011612))', '(i32.trunc_f64_s (f64.const 5e-324))', '(i32.reinterpret_f32 (f32.const 1.401298464324817e-45))']) : pick(['(local.get $a)', '(i32.const 3)', '(call $h)'])
const build = (n) => { let o = '', c = ''; for (let i = 0; i < n; i++) { const [a, b] = steps[unit[i % unitLen]]; o += a; c = b + c } return `(func $f (param $a i32) (result i32) ${o}${leaf}${c})` }
let n = 1
const cap = Number(process.env.CAP ?? 1e9)
while (n < cap && nestingOf(build(n + 1)) <= 7000) n++
const f = build(n)
writeFileSync(process.argv[3], `(module (memory 1) (func $g (param i32 i32) (result i32) (local.get 0)) (func $h (result i32) (i32.const 1))\n${f}\n(export "f" (func $f)))`)
console.log(`seed ${seed} unit ${unit.join(',')} leaf ${leaf} n ${n} nest ${nestingOf(f)}`)
