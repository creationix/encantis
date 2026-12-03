// Oracle for examples/math/trig: runs two builds of trig.ents (and of
// write-float.ents) with the host's math as JavaScript's Math, and compares
// to_polar and from_polar with JavaScript and with each other, the text
// main() prints, and the text write-float writes, over many floats.
//
//   bun trig-oracle.ts trig <base.wasm> <new.wasm>
//   bun trig-oracle.ts float <base.wasm> <new.wasm>

import { exposeInternals } from '../wasm-info.ts'

const [mode, basePath, newPath] = process.argv.slice(2)

async function load(path: string, onPrint: (text: string) => void) {
  const bytes = new Uint8Array(await Bun.file(path).arrayBuffer())
  const { bytes: exposed } = exposeInternals(bytes, { memory: true, globals: false })
  let mem: WebAssembly.Memory
  const imports = {
    math: { sin: Math.sin, cos: Math.cos, atan2: Math.atan2 },
    sys: {
      print(ptr: number, len: number) {
        const view = new DataView(mem.buffer)
        let text = ''
        for (let k = 0; k < len; k++) {
          const p = view.getUint32(ptr + 8 * k, true)
          const n = view.getUint32(ptr + 8 * k + 4, true)
          text += new TextDecoder().decode(new Uint8Array(mem.buffer, p, n))
        }
        onPrint(text)
      },
    },
  }
  const { instance } = await WebAssembly.instantiate(exposed, imports)
  const ex = instance.exports as Record<string, any>
  mem = (ex.memory ?? ex.__oracle_memory) as WebAssembly.Memory
  return { ex, mem: () => mem }
}

// Floats: edges, then random bit patterns and random magnitudes.
let seed = 12345
function rnd(): number {
  seed ^= seed << 13; seed >>>= 0
  seed ^= seed >>> 17
  seed ^= seed << 5; seed >>>= 0
  return seed
}
function randomBits(): number {
  const b = new DataView(new ArrayBuffer(8))
  b.setUint32(0, rnd(), true)
  b.setUint32(4, rnd(), true)
  return b.getFloat64(0, true)
}
const edges = [0, -0, 1, -1, 0.5, -0.5, 3.1, 4.2, 1e-300, -1e-300, 5e-324, -5e-324, 1e300, -1e300,
  Number.MAX_VALUE, -Number.MAX_VALUE, Infinity, -Infinity, NaN, Math.PI, -Math.PI, 2 ** 53, 2 ** 64,
  2 ** 64 - 2048, 1.8446744073709552e19, 0.1, 0.2, 0.3, 123.456, -123.456, 99999.5, 0.001, 0.00390625]
function floats(n: number): number[] {
  const out = [...edges]
  while (out.length < n) {
    const k = rnd() % 3
    if (k === 0) out.push(randomBits())
    else if (k === 1) out.push((rnd() / 2 ** 32 - 0.5) * 10 ** ((rnd() % 40) - 20))
    else out.push((rnd() % 200000 - 100000) / 2 ** (rnd() % 20))
  }
  return out
}
const same = (a: number, b: number) => Object.is(a, b) || (Number.isNaN(a) && Number.isNaN(b))

let mismatches = 0
function report(what: string) {
  mismatches++
  if (mismatches <= 20) console.log(`MISMATCH ${what}`)
}

if (mode === 'trig') {
  const printed: Record<string, string[]> = { base: [], new: [] }
  const b = await load(basePath, t => printed.base.push(t))
  const n = await load(newPath, t => printed.new.push(t))
  const xs = floats(400)
  let calls = 0
  for (const x of xs) {
    for (const y of [xs[rnd() % xs.length], xs[rnd() % xs.length], 0, -0, 1]) {
      calls++
      const rb = b.ex.to_polar(x, y)
      const rn = n.ex.to_polar(x, y)
      const want = [Math.sqrt(x * x + y * y), Math.atan2(y, x)]
      for (const k of [0, 1]) {
        if (!same(rb[k], rn[k])) report(`to_polar(${x}, ${y})[${k}]: base ${rb[k]} new ${rn[k]}`)
        if (!same(rn[k], want[k])) report(`to_polar(${x}, ${y})[${k}]: new ${rn[k]} js ${want[k]}`)
      }
      const fb = b.ex.from_polar(x, y)
      const fn = n.ex.from_polar(x, y)
      const fwant = [Math.cos(y) * x, Math.sin(y) * x]
      for (const k of [0, 1]) {
        if (!same(fb[k], fn[k])) report(`from_polar(${x}, ${y})[${k}]: base ${fb[k]} new ${fn[k]}`)
        if (!same(fn[k], fwant[k])) report(`from_polar(${x}, ${y})[${k}]: new ${fn[k]} js ${fwant[k]}`)
      }
    }
  }
  for (let k = 0; k < 3; k++) {
    b.ex.main()
    n.ex.main()
  }
  if (JSON.stringify(printed.base) !== JSON.stringify(printed.new)) report(`main printed ${JSON.stringify(printed.base)} / ${JSON.stringify(printed.new)}`)
  console.log(`trig: ${calls * 2} calls of to_polar and from_polar, main 3 times, printed ${JSON.stringify(printed.new.slice(0, 2))}`)
} else if (mode === 'float') {
  const b = await load(basePath, () => {})
  const n = await load(newPath, () => {})
  const write = (m: Awaited<ReturnType<typeof load>>, len: number, v: number): string => {
    const at = 4096
    new Uint8Array(m.mem().buffer, at, 64).fill(0xAA)
    try {
      const [p, l] = m.ex['write-float'](at, len, v)
      if (p !== at || l > len) return `bad slice ${p},${l}`
      return new TextDecoder().decode(new Uint8Array(m.mem().buffer, p, l)) + '|' + Array.from(new Uint8Array(m.mem().buffer, at, 64)).join(',')
    } catch (e) {
      return `trap ${(e as Error).message}`
    }
  }
  const vs = floats(3000)
  let calls = 0
  let traps = 0
  for (const v of vs) {
    for (const len of [0, 1, 2, 3, 4, 5, 6, 8, 10, 12, 16, 20, 24, 30, 40]) {
      calls++
      const sb = write(b, len, v)
      const sn = write(n, len, v)
      if (sb.startsWith('trap')) traps++
      if (sb !== sn) report(`write-float(len ${len}, ${v}): base ${sb.slice(0, 40)} new ${sn.slice(0, 40)}`)
      // The text read back is val cut off to the digits written.
      if (!sn.startsWith('trap') && len >= 40 && Number.isFinite(v)) {
        const text = sn.split('|')[0]
        const back = Number(text)
        const err = Math.abs(back - v)
        if (!(err <= Math.abs(v) * 1e-9 + 1e-30 || err < 10 ** -(len - text.indexOf('.') - 1) * 2)) report(`write-float(${v}) wrote ${text}`)
      }
    }
  }
  console.log(`float: ${calls} calls (${traps} trap in base), 64 bytes around the buffer compared`)
}
console.log(mismatches === 0 ? 'IDENTICAL' : `${mismatches} MISMATCHES`)
process.exit(mismatches === 0 ? 0 : 1)
