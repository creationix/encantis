const root = process.argv[2] ?? '$ENCANTIS'
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const { recoverParse } = await import(`${root}/packages/extension/src/server/recover.ts`)
const cases: [string, string][] = [
  ['junk line', 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\nlet = \n'],
  ['unclosed brace', 'func a() -> u32 {\n  let x = 1\n\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['missing expr in body', 'func a() -> u32 {\n  let x = \n  return 1\n}\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['bad sig', 'func a( -> u32 => 1\nfunc b() -> u32 => 2\n'],
  ['unterminated string', 'func a() -> []u8 => "abc\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['unterminated template', 'func a() -> [][]u8 => `abc\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['unterminated quote', "func a() -> u8 => 'x\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n"],
  ['unterminated comment', 'func a() -> u32 => 1 /* x\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['typo keyword', 'fucn a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => b()\n'],
  ['extra close', 'func a() -> u32 => 1\n}\nfunc b() -> u32 => 2\n'],
  ['half call', 'func a() -> u32 => 1\nexport func f() -> u32 {\n  return a(\n}\nfunc b() -> u32 => 2\n'],
  ['two broken', 'func a() -> u32 => \nfunc b() -> u32 => 2\nfunc c( => 3\nexport func f() -> u32 => b()\n'],
  ['empty literal', "func a() -> u8 => ''\nfunc b() -> u32 => 2\n"],
  ['template func line', 'func a() -> [][]u8 => `x\nfunc b() -> u32 => 2\n` + \nfunc c() -> u32 => 3\n'],
]
for (const [label, src] of cases) {
  const r = recoverParse(src, (t: string) => parse(t))
  console.log(label.padEnd(22), r ? `decls=${r.module.decls.map((d: any) => (d.item ?? d).ident).join(',')} leftOut=${JSON.stringify(r.leftOut.map((s: any) => src.slice(s.start, s.end)))}` : 'NULL')
}
