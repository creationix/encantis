// Scripted oracle for examples/types/pointer-globals.ents (probe builds, with
// memory and the three globals exported by wasm-dis/wasm-as).
//
// Part 1: total(n) on fresh instances for n = 0..800 and edge values: result,
//   trap, globals and memory, base against new, and the result against the
//   model sum(3i + i*i).
// Part 2: one instance each, long random sequences of setup(n), fill(),
//   total(n) with n <= 341 only (expected identical, call by call: results,
//   globals, the whole memory), and with n from the whole range (expected to
//   differ only where n >= 342, and then only as "new traps unreachable").
//
//   bun oracle.ts <base-x.wasm> <new-x.wasm>
import { readFileSync } from 'node:fs'

const [baseP, newP] = process.argv.slice(2)
const bytesA = readFileSync(baseP), bytesB = readFileSync(newP)
const make = async (b: Buffer) => (await WebAssembly.instantiate(b, {})).instance.exports as any
const LIMIT = 341

function call(m: any, f: string, n?: number) {
  try {
    const r = n === undefined ? m[f]() : m[f](n)
    return { r: r === undefined ? 'void' : String(r >>> 0) }
  } catch (e: any) {
    return { trap: String(e.message) }
  }
}
const state = (m: any) => `${m.g0.value >>> 0},${m.g1.value >>> 0},${m.g2.value >>> 0}`
const memEq = (a: any, b: any) => Buffer.compare(Buffer.from(a.mem.buffer), Buffer.from(b.mem.buffer)) === 0
const model = (n: number) => {
  let s = 0
  for (let i = 0; i < n; i++) s = (s + 3 * i + Math.imul(i, i)) >>> 0
  return String(s)
}

let seed = 777
const rnd = () => { seed ^= seed << 13; seed >>>= 0; seed ^= seed >>> 17; seed ^= seed << 5; seed >>>= 0; return seed }

// Part 1
const edges = [341, 342, 343, 1000, 5460, 5461, 65535, 0x7fffffff, 0x80000000, 0xffffffff]
let same = 0, differ = 0, firstDiffer = -1, unexpected = 0, modelBad = 0
const ns = [...Array(801).keys(), ...edges]
for (const n of ns) {
  const A = await make(bytesA), B = await make(bytesB)
  const a = call(A, 'total', n), b = call(B, 'total', n)
  const eq = JSON.stringify(a) === JSON.stringify(b) && state(A) === state(B) && memEq(A, B)
  if (eq) same++
  else {
    differ++
    if (firstDiffer < 0) firstDiffer = n
    // Expected: n > LIMIT and new traps unreachable with globals as at the start.
    if (!(n > LIMIT && /unreachable/i.test(b.trap ?? '') && state(B) === '0,0,0')) {
      unexpected++
      console.log(`UNEXPECTED total(${n}): base ${JSON.stringify(a)} [${state(A)}] new ${JSON.stringify(b)} [${state(B)}]`)
    }
  }
  if (n <= LIMIT && b.r !== model(n)) { modelBad++; console.log(`MODEL total(${n}) new ${b.r} model ${model(n)}`) }
  if (n === 342 || n === 5460 || n === 5461) console.log(`total(${n}): base ${JSON.stringify(a)} new ${JSON.stringify(b)}`)
}
console.log(`part 1: ${ns.length} fresh calls, ${same} same, ${differ} differ (first at n = ${firstDiffer}), ${unexpected} unexpected, ${modelBad} off the model`)

// Part 2
for (const wide of [false, true]) {
  for (let run = 0; run < 3; run++) {
    const A = await make(bytesA), B = await make(bytesB)
    let calls = 0, diffs = 0, expectedDiffs = 0, bad = 0
    const pastSpace = false
    for (let k = 0; k < 4000; k++) {
      const f = ['setup', 'fill', 'total'][rnd() % 3]
      let n = rnd() % 3 === 0 ? [0, 1, 2, 340, 341][rnd() % 5] : rnd() % (LIMIT + 1)
      if (wide && rnd() % 5 === 0) n = [342, 343, 500, 2000, 5460][rnd() % 5]
      const a = call(A, f, f === 'fill' ? undefined : n), b = call(B, f, f === 'fill' ? undefined : n)
      calls++
      const memOk = pastSpace
        ? Buffer.compare(Buffer.from(A.mem.buffer, 0, 8 + 4096), Buffer.from(B.mem.buffer, 0, 8 + 4096)) === 0
        : memEq(A, B)
      const eq = JSON.stringify(a) === JSON.stringify(b) && state(A) === state(B) && memOk
      if (!eq) {
        diffs++
        if (f !== 'fill' && n > LIMIT && /unreachable/i.test(b.trap ?? '')) {
          expectedDiffs++
          // Bring the two back to one state: base's call ran, new's did not.
          // Redo the same setup on both with a small n so later calls compare.
          // Copy base's whole state (memory and globals) into new, so later
          // calls start from one state again.
          new Uint8Array(B.mem.buffer).set(new Uint8Array(A.mem.buffer))
          B.g0.value = A.g0.value; B.g1.value = A.g1.value; B.g2.value = A.g2.value
        } else if (f === 'fill' && state(A) !== state(B)) {
          bad++
        } else {
          bad++
          if (bad < 5) console.log(`BAD ${wide ? 'wide' : 'narrow'} run ${run} call ${k} ${f}(${n}): base ${JSON.stringify(a)} [${state(A)}] new ${JSON.stringify(b)} [${state(B)}] mem ${memOk}`)
        }
      }
    }
    console.log(`part 2 ${wide ? 'with n > 341' : 'n <= 341 only'} run ${run}: ${calls} calls, ${diffs} differ, ${expectedDiffs} of them new trapping on n > 341, ${bad} unexpected`)
  }
}
