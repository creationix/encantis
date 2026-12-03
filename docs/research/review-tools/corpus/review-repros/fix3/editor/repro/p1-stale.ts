import { server } from './harness'
const tree = process.argv[2]
const show = (label: string, v: unknown) => console.log(`${tree} ${label}: ${JSON.stringify(v)}`)
// the code review's case: change a() to b() while another line does not parse
const before = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => a()\n'
const s = server(before)
show('ok def a', s.def(before.lastIndexOf('a()')))
const broken = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\nlet = \n'
s.change(broken)
show('broken def b', s.def(broken.lastIndexOf('b()')))
show('broken refs b', s.refs(broken.lastIndexOf('b()')))
show('broken hover b', s.hover(broken.lastIndexOf('b()')))
show('broken def at decl of b', s.def(broken.indexOf('b()')))
// Neighbour: text shifted by an inserted line while broken
const shifted = '// note\nfunc a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\nlet = \n'
s.change(shifted)
show('shifted def b', s.def(shifted.lastIndexOf('b()')))
show('shifted hover f', s.hover(shifted.indexOf('f()')))
show('shifted hover b decl', s.hover(shifted.indexOf('b()')))
// Back to text that parses: answered from its own analysis
const fixed = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'
s.change(fixed)
show('fixed def b', s.def(fixed.lastIndexOf('b()')))
show('fixed refs b', s.refs(fixed.lastIndexOf('b()')))
show('fixed hover b', s.hover(fixed.lastIndexOf('b()')))
// Neighbour: text that parses but does not check (type error): analysis is current
const typeErr = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => a()\nfunc g() -> u32 => b() + true\n'
s.change(typeErr)
show('type error def a', s.def(typeErr.lastIndexOf('a()')))
show('type error refs b', s.refs(typeErr.lastIndexOf('b()')))
// Neighbour: a local renamed while broken
const loc0 = 'export func f(x: u32) -> u32 {\n  let y = x\n  return y\n}\n'
const t = server(loc0)
const loc1 = 'export func f(x: u32) -> u32 {\n  let z = x\n  return z\n}\nlet =\n'
t.change(loc1)
show('local def z broken', t.def(loc1.lastIndexOf('z')))
show('local hover z broken', t.hover(loc1.lastIndexOf('z')))
