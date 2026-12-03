const bytes = await Bun.file(process.argv[2]).arrayBuffer()
const { instance } = await WebAssembly.instantiate(bytes, {})
const e = instance.exports as any
const start = e.top_after()
try { console.log('wraps() =', e.wraps(), ' mark() - start =', e.top_after() - start) }
catch (err) { console.log('wraps() traps:', String(err)) }
