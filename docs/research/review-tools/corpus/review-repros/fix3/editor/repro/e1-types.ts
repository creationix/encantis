import { server } from './harness'
const tree = process.argv[2]
const show = (label: string, v: unknown) => console.log(`${label}: ${JSON.stringify(v)}`)
const ok = 'type P = (x: i32, y: i32)\nglobal count: u64 = 0\nexport func g(p: P) -> i32 {\n  let c = count\n  let q = p\n  return p.x\n}\n'
const s = server(ok, 'file:///types.ents')
show('ok hover p', s.hover(ok.indexOf('p: P')))
show('ok hover c', s.hover(ok.indexOf('c = count')))
const broken = 'type P = (x: i32, y:\nglobal count: u64 = \nexport func g(p: P) -> i32 {\n  let c = count\n  let q = p\n  return p.x\n}\n'
s.change(broken)
show('broken hover p', s.hover(broken.indexOf('p: P')))
show('broken hover q', s.hover(broken.indexOf('q = p')))
show('broken hover c', s.hover(broken.indexOf('c = count')))
show('broken hover x', s.hover(broken.indexOf('p.x') + 2))
show('broken hover g', s.hover(broken.indexOf('g(p')))
