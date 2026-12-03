import { run, instantiate } from './h.ts'
const vals = ['1e-45', '1e-46', '7e-46', '1.4e-45', '3.4028235e38', '3.4028236e38', '3.40282356779733661637539395458142568448e38', '1.17549435e-38', '1.1754942e-38', '0.1', '16777217.0', '1.000000059604644775390625', '1.0000000596046448', '-0.0', '2.5', '1e38', '0.30000001192092896']
const f32 = (x: number) => Math.fround(x)
for (const v of vals) {
  const src = `data d: *[1]f32 = [${v}]\nexport memory 1\nexport func c() -> f32 => ${v}\nexport func e() -> f32 => d[0]\ndef k: f32 = ${v}\nexport func g() -> f32 => k\n`
  const line: string[] = [v.padEnd(44)]
  for (const root of ['old', 'new']) {
    const r: any = await run(root, src)
    if (r.errs?.length) { line.push(`${root}: ERR ${r.errs.join('; ').slice(0, 80)}`); continue }
    try { const x = await instantiate(r.wat); const show = (n: number) => Object.is(n, -0) ? '-0' : String(n); line.push(`${root}: c=${show(x.c())} e=${show(x.e())} g=${show(x.g())} js=${show(f32(Number(v)))}`) } catch (e) { line.push(`${root}: INVALID ${String(e).slice(0, 120)}`) }
  }
  console.log(line.join(' | '))
}
