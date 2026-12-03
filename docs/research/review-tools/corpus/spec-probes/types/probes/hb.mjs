const bytes = await Bun.file(process.argv[2]).arrayBuffer()
const obj = {}
const mod = await WebAssembly.instantiate(bytes, { env: { make: () => null, g: new WebAssembly.Global({ value: 'externref', mutable: false }, obj) } })
const e = mod.instance.exports
const tryit = (name, f) => { try { console.log(name, f()) } catch (err) { console.log(name, 'TRAP', err.message) } }
tryit('take(obj)', () => e.take(obj))
tryit('take(null)', () => e.take(null))
tryit('take(undefined)', () => e.take(undefined))
tryit('opt(null)', () => e.opt(null))
tryit('opt(undefined)', () => e.opt(undefined))
tryit('opt(obj)', () => e.opt(obj))
tryit('give() with make->null', () => e.give())
tryit('inner(null)', () => e.inner(null))
try {
  await WebAssembly.instantiate(bytes, { env: { make: () => obj, g: new WebAssembly.Global({ value: 'externref', mutable: false }, null) } })
  console.log('start with null global: ok')
} catch (err) { console.log('start with null global: TRAP', err.message) }
