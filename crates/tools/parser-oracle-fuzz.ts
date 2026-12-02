// Writes extra cases for parser-oracle.ts: sources chosen for the corners of
// the parser, and every case of its corpus cut short, with a character
// removed, or with a token put in at a random place (the same ones each run),
// which is mostly syntax errors at places no example has one.
//
//   bun crates/tools/parser-oracle-fuzz.ts extra.json [mutations per case]
//   bun crates/tools/parser-oracle.ts target/parser-oracle-fuzz extra.json

import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const root = join(import.meta.dir, '../..')
const perCase = Number(process.argv[3] ?? 6)
type Extra = { name: string; rule?: string; source: string }
const extras: Extra[] = []

const deep = (n: number) => `func f() => ${'('.repeat(n)}1${')'.repeat(n)}`
const hand: [string, string, string?][] = [
  ['empty', ''],
  ['blank', '  \n\t// c\n'],
  ['shebang', '#!/usr/bin/env encantis\nfunc f() => 1\n'],
  ['shebang only', '#!x'],
  ['shebang astral', '#!😀 é\nfunc f() => 1'],
  ['bom', '﻿func f() => 1'],
  ['crlf', 'func f() {\r\n  let a = 1\r\n  a +\r\n}\r\n'],
  ['crlf error', 'func f() {\r\n  let a = \r\n}\r\nfunc g() => )\r\n'],
  ['astral offsets', 'data s = "😀é"\nfunc f() => "😀"  // 😀\nfunc g() => `a😀${1}é`\n'],
  ['astral error', 'func f() => "😀" 😀'],
  ['unicode ident', 'func f(aé: i32, bΩ-1: i32) => aé + bΩ-1'],
  ['unicode ident start', 'func é() => 1'],
  ['deep 128', deep(120)],
  ['deep 129', deep(129)],
  ['deep prefixes', `func f() => ${'-'.repeat(130)}x`],
  ['deep types', `type T = ${'*'.repeat(140)}u8`],
  ['deep template', `func f() => ${'`${'.repeat(130)}1${'}`'.repeat(130)}`],
  ['def use', 'def n = 4\ndef m: u8 = n\nfunc f() => n + m - n\nfunc g(xs: [n]u8, y: u32#n) => -n'],
  ['def in test', 'def a = 1\ntest "t" { def b = 2\n assert a + b == 3\n test { def c = b } }\nfunc f() => b'],
  ['def mut', 'def a = [1, 2]\ndef b = mut [3]\ndef c: [2]u8 = [1, 2]\nfunc f() { let x = mut a\n let y = b\n let z = mut b\n let w = mut c }'],
  ['def mut of def', 'def a = [1, 2]\ndef b = mut a\nfunc f() => b'],
  ['def order', 'def n = 2\ndef k = 3\ndef xs: [n]u8 = [k, k]\ndata ys: [k]u8 = [n, n, n]\nfunc f(a: [n][k]u8) => a'],
  ['def float zero', 'def z: f32 = 0\ndef zf: F = 0\ndef zi: i32 = 0\nfunc f() => (-z, -zf, -zi, -0, -0.0, -(1), - 1:i32, -1 as f32)'],
  ['def complex', 'def a = if x { let q = 1\n q } else { 2 }\ndef m = match x { 1 => 2, _ => { return 3 } }\nfunc f() => a + m'],
  ['def call', 'def a = f(x:, y: 1, 2).z[0][1..2] ?? sizeof(u8)\nfunc g() => a'],
  ['neg literals', 'func f() => (-1, - 2, -0x10, -1.5, -x, -(1), -1:u8, -1 as u8, --1, -1.0e3)'],
  ['f32 midpoint', 'func f() => (1.0000000596046448, 1.00000005960464477539062500001, -1.0000000596046448, 16777217.0, 3.4028235677973366e38, 1.5, 0.1)'],
  ['floats', 'func f() => (1.0e10, 1.5E-3, 1.0e+2, 123456789012345678901234567890.0, 0.000001, 1.0e400, 1.0e-400)'],
  ['ints', 'func f() => (0x1F, 0b101, 0o17, 0d1a, 0dAB9, 123456789012345678901234567890, 0xFFFFFFFFFFFFFFFFFFFFFFFF)'],
  ['memory', 'memory 1 2\nexport memory\nmemory 0x10\nmemory -1\nmemory 0d1a 0b11'],
  ['strings', 'data a = "a\\n\\t\\r\\\\\\"\\\'\\x00\\xff\\u{1F600}\\u{0000041}"\ndata b = x"de ad\n be ef"\ndata c = b"aGVsbG8="\ndata d = \'a\'\ndata e = \'ok\\x41\\u{1F600}😀\''],
  ['empty quotes', "func f() => ''"],
  ['bad unicode', 'func f() => "\\u{110000}"'],
  ['bad unicode long', 'func f() => "\\u{0000000041}" + "\\u{1234567}"'],
  ['surrogate', 'func f() => "\\u{D800}"'],
  ['surrogate in template', 'func f() => `a${1}\\u{dfff}`'],
  ['import bad utf8', 'import "a\\x80" "f" func f()'],
  ['import bad utf8 2', 'import "ok" ("a\\xe2\\x82" func f())'],
  ['export bad utf8', 'export "\\xff" func f() => 1'],
  ['import bom', 'import "\\xef\\xbb\\xbfa" "f" func f()'],
  ['test name', 'test "a\\x80b" { }\ntest "\\xef\\xbb\\xbfa" { }'],
  ['export anonymous', 'export func (a: i32) => a'],
  ['export destructured', 'export global (a, b) = (1, 2)'],
  ['export forms', 'export func f() => 1\nexport "g" func (a: i32) => a\nexport global g = 1\nexport memory 1\nexport func Vec(comptime T: type) -> type => (a: T)'],
  ['hex comment', 'data a = x"ab /*c*/"'],
  ['hex comment even', 'data a = x"ab /*cd*/"'],
  ['hex line comment', 'data a = x"ab // cd\n ef"'],
  ['hex unicode', 'data a = x"ab /*éé*/"'],
  ['b64 bad', 'data a = b"a"'],
  ['b64 pad', 'data a = b"YQ=="\ndata b = b"YQ"\ndata c = b"YWI="\ndata d = b"Y W J j"'],
  ['b64 bad pad', 'data a = b"YQ="'],
  ['b64 unicode', 'data a = b"éé"'],
  ['mut errors', 'func f() => mut x'],
  ['mut call', 'func f() => mut "ab".fill(1)[0]'],
  ['mut forms', 'func f() => (mut "a", mut [1], mut [0; 4], mut (1, 2), mut \'ab\', mut [1]:[1]u8, mut `a`)'],
  ['mut group', 'func f() => mut (x)'],
  ['mut def call', 'def a = "ab"\nfunc f() => mut a.len'],
  ['types', 'type A = ?[*]mut u8\ntype B = ?[]u8\ntype C = ?*mut u8\ntype D = ?Canvas\ntype E = [4x4]mut f32\ntype F = [_]u8\ntype G = [!]u8\ntype H = [5x?]u8\ntype I = [n + 1]mut u8\ntype J = [N]u8\ntype K = [*]u8\ntype L = (a: i32, u8) -> ()\ntype M = int(-5)\ntype N = float(1.5)\ntype O = u8#16\ntype P = u32#(n * 2)\ntype Q = Vec(u32, 8, Map(K, V))\ntype R = host\ntype S = ^u8\ntype T = [0x10]u8\ntype U = [!x!]u8\ntype V = [4]u8 -> [2]u8 -> u8'],
  ['params', 'func f(comptime T: type, comptime t: type, comptime n: u32, comptime N: u32, T: type, x: T, u8) -> (q: T, r: T) => x\nfunc Vec(comptime T: type, n: u32) -> type => (p: [*]T, n: u32)\nfunc u8 -> u8 => 1\ninline func () {}'],
  ['imports', 'import "env" (\n "a" func a(x: i32) -> i32\n "b" func (i32)\n "c" global c: i32\n "d" func Vec(comptime T: type) -> type\n "e" func i32 -> i32\n)\nimport "m" "x" func x()'],
  ['enums', 'enum Color { Red, Green(u8), Blue(r: u8, g: u8,), }\nenum E {}'],
  ['statements', 'func f() {\n let a, b = g()\n set a, b = g()\n let (x:, y: z, (p, q)): T = v\n set c: u8 = 1\n while a { break when b\n continue }\n for i, v in xs => g(v)\n for v in xs { }\n loop { return }\n return 1 when c\n return when c\n defer g()\n assert a == b\n a.b[1].*.u32 += 2\n a[1..] <<<= 3\n a.0 = 1\n func h() => 1\n h()\n}'],
  ['exprs', 'func f() => a ?? b || c && !d == e | f ^ g & h << i + j * -k as u8\nfunc g() => a.b.0.*.u32.u32s(1, x:, y: 2)[1][..][1..2][..3]\nfunc h() => (a < b) != (c >= d) <<< 1 >>> 2 +| 3 -| 4 *| 5 % 6 / 7'],
  ['if match', "func f() => if let Some(x) = y { 1 } elif let (a, b: c, d:) = z => 2 elif w { 3 } else => 4\nfunc g() => match x { Point(0, y), (a, _) => 1, Red => { 2 } 'a', 'ok', 1.5, true, -3 => 3, _ => 4, n => n }"],
  ['args', 'func f() => g([]u8, *T, ?Canvas, [4]u8, u8#4, u32#(n), (u32) -> u32, (name: []u8, at: Point), u32, Point, (q: i32), x: 1, y:, [1, 2], Vec(u32))'],
  ['tuples', 'func f() => ((), (1), (1, 2), (a: 1), ((1)), (x:))'],
  ['arrays', 'func f() => ([], [1], [1, 2,], [0; 4], [[1], [2]], [1; n + 1])'],
  ['templates', 'func f() => (``, `a`, `a${b}`, `${a}${b}c`, `\\`\\${\\n}`, `a${`b${c}`}d`)'],
  ['sizeof', 'func f() => sizeof(u8) + sizeof data + sizeof (Vec(u8))'],
  ['lambda', 'func f() => xs.any(|x| x > 1)'],
  ['lambda 2', 'func f() => xs.any(|| true)'],
  ['arrow lambda', 'func f() => xs.any((x) => x)'],
  ['arrow lambda 2', 'func f() { let g = x => x }'],
  ['arrow type lambda', 'func f() { let g = (x: u32) -> u32 => x }'],
  ['fn decl', 'fn twice(x: u32) => x'],
  ['fn value', 'func f() => xs.any(fn(x) { x })'],
  ['fn named fn', 'func fn (x: i32) => x\nfunc f() => fn(1) +'],
  ['func value', 'func f() => xs.any(func(x: i32) => x)'],
  ['export in body', 'func f() {\n  export func g() => 1\n}'],
  ['export in body 2', 'func f() {\n let a = 1\n  export "g" inline func g() => 1\n}'],
  ['unclosed', 'func f() {\n  let a = 1\n\nfunc g() => 2\n'],
  ['unclosed 2', 'func f() {\n  if a {\n  let s = "}"\n  // }\n\nexport func g() => `${ {} }`\ntype T = u8'],
  ['unclosed eof', 'func f() {\n  g(\nfunc h() => 1'],
  ['unclosed template', 'func f() {\n  let a = `${ 1\nfunc g() {}\n'],
  ['error at eof', 'func f() => 1 +'],
  ['error first line', ')'],
  ['error newline first', '\n)'],
  ['error many lines', 'func a() => 1\nfunc b() => 2\nfunc c() => 3\nfunc d() => 4\nfunc e() => 5\nfunc f() => 6\nfunc g() => 7\nfunc h() => 8\nfunc i() => 9\nfunc j() => (\nfunc k() => 11'],
  ['error in string', 'data a = "abc\ndata b = 1'],
  ['error bad escape', 'data a = "a\\q"'],
  ['error in hex', 'data a = x"abc"'],
  ['error in type', 'type T = [*:0]u8'],
  ['error in type 2', 'type T = [!u8]'],
  ['error keyword', 'func f() => let'],
  ['error ident', 'func f(If: i32) => 1'],
  ['error float', 'func f() => 1.'],
  ['error exponent', 'func f() => 1.0e'],
  ['error apply space', 'type T = Vec (u32)'],
  ['error ranged', 'type T = u8# 4'],
  ['error comment', 'func f() => 1 /* open'],
  ['error number ident', 'func f() => 1abc'],
  ['error assign', 'func f() { a + 1 = 2 }'],
  ['error tab', 'func f() {\n\tlet a = \t)\n}'],
  // Other start rules
  ['Expr', ' 1 + 2 ', 'Expr'],
  ['Expr error', '1 +', 'Expr'],
  ['Expr trailing', '1 2', 'Expr'],
  ['Type', '[]mut u8 ', 'Type'],
  ['Statement', 'let a = 1', 'Statement'],
  ['Statement func', 'func f() => 1', 'Statement'],
  ['FuncDecl', 'func f() => 1 // c', 'FuncDecl'],
  ['EnumDecl', 'enum A { B }\n', 'EnumDecl'],
  ['ident', 'abc', 'ident'],
  ['ident space', ' abc', 'ident'],
  ['ident keyword', 'if', 'ident'],
  ['intLiteral', '-0x10', 'intLiteral'],
  ['literal', "'ab'", 'literal'],
  ['arrayFramings', '4x_x!x?', 'arrayFramings'],
  ['arrayFraming', '12', 'arrayFraming'],
  ['PatternWithType', '(a, b): T', 'PatternWithType'],
  ['AccessSuffix', '.u32', 'AccessSuffix'],
  ['AccessSuffix slice', '[1..]', 'AccessSuffix'],
  ['PostfixOp', '(1, x:)', 'PostfixOp'],
  ['Arg', 'x: 1', 'Arg'],
  ['ArgList', 'x: 1, []u8, y', 'ArgList'],
  ['FieldList', 'a: i32, u8', 'FieldList'],
  ['Param', 'comptime T: type', 'Param'],
  ['MatchArm', 'A(x), _ => 1,', 'MatchArm'],
  ['MatchPattern', "'ok'", 'MatchPattern'],
  ['Pattern', '(a, b: c, d:)', 'Pattern'],
  ['ForBinding', 'i, v', 'ForBinding'],
  ['ElifBranch', 'elif a { 1 }', 'ElifBranch'],
  ['Body', '=> 1', 'Body'],
  ['Block', '{ let a = 1 }', 'Block'],
  ['FuncSignature', '(a: i32) -> i32', 'FuncSignature'],
  ['ImportItem', 'global g: i32', 'ImportItem'],
  ['ImportGroupItem', '"a" func f()', 'ImportGroupItem'],
  ['TypeArg', '8', 'TypeArg'],
  ['TestDecl', 'test "x" { def a = [1]\n let b = mut a }', 'TestDecl'],
  ['DefDecl', 'def a: u8 = 1', 'DefDecl'],
  ['Declaration', 'memory 1', 'Declaration'],
  ['escapeSeq', '\\x41', 'escapeSeq'],
  ['escapeSeq unicode', '\\u{41}', 'escapeSeq'],
  ['dqChar', 'a', 'dqChar'],
  ['stringLiteral', '"a"', 'stringLiteral'],
  ['keyword', 'while', 'keyword'],
  ['assignOp', '<<<=', 'assignOp'],
  ['digit', '5', 'digit'],
  ['letter error', '5', 'letter'],
  ['space', ' ', 'space'],
  ['any', '😀', 'any'],
  ['end', '', 'end'],
  ['TemplateLiteral', '`a${1}`', 'TemplateLiteral'],
  ['EnumVariant', 'A(u8),', 'EnumVariant'],
  ['WhenClause', 'when a', 'WhenClause'],
  ['LValue', 'a.b[1]', 'LValue'],
  ['rangedUnsigned', 'u8#12', 'rangedUnsigned'],
  ['PrimitiveType', 'u512', 'PrimitiveType'],
  ['ComptimeType', 'int(5)', 'ComptimeType'],
  ['typeIdent', 'Foo-bar_1', 'typeIdent'],
  ['boolLiteral', 'true', 'boolLiteral'],
]
for (const [name, source, rule] of hand) extras.push({ name, source, rule })

// The corpus, as parser-oracle.ts reads it
const corpus: { name: string; rule?: string; source: string }[] = []
function walk(dir: string) {
  let entries: string[]
  try {
    entries = readdirSync(dir).sort()
  } catch {
    return
  }
  for (const entry of entries) {
    const path = join(dir, entry)
    if (statSync(path).isDirectory()) walk(path)
    else if (entry.endsWith('.ents')) corpus.push({ name: path.slice(root.length + 1), source: readFileSync(path, 'utf8') })
  }
}
for (const dir of ['examples', 'lib', 'packages/compiler/tests/fixtures', 'packages/compiler/__fixtures__']) walk(join(root, dir))
for (const file of ['spec/syntax.md', 'spec/checks.md', 'spec/generics.md', 'docs/encantis.md']) {
  const lines = readFileSync(join(root, file), 'utf8').replace(/\r\n/g, '\n').split('\n')
  let open: { ents: boolean; meta: string; line: number; text: string[] } | null = null
  lines.forEach((line, i) => {
    if (open) {
      if (line.startsWith('```')) {
        const rule = open.meta === '' || open.meta === 'same-wasm' ? undefined : open.meta
        if (open.ents) corpus.push({ name: `${file}:${open.line}`, rule, source: open.text.join('\n') })
        open = null
      } else open.text.push(line)
    } else {
      const fence = /^```(\S*)\s*(.*)$/.exec(line)
      if (fence) open = { ents: fence[1] === 'ents', meta: fence[2].trim(), line: i + 1, text: [] }
    }
  })
}

// mulberry32
let seed = 0x9e3779b9
const random = () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const pick = (n: number) => Math.floor(random() * n)
const TOKENS = [
  '(', ')', '{', '}', '[', ']', ',', ':', ';', '=>', '->', '=', '==', '|', '||', '&', '*', '-', '?', '!', '.', '..', '#', '"', "'", '`', '${',
  ' mut ', ' fn ', ' func ', ' export ', ' let ', ' if ', ' else ', ' as ', ' type ', ' comptime ', ' def n = 1\n', '|x| ', "''", '"\\u{110000}"',
  '\n', ' ', '1', 'x', 'T', 'é', '😀', '/*', '//', '\\', '_', ' when ', ' in ', ' 0x', ' 1.', ' sizeof ', ' host ', ' test { ', ' match ',
]
for (const c of corpus) {
  if (c.source.length > 20000) continue
  for (let k = 0; k < perCase; k++) {
    const s = c.source
    const at = pick(s.length + 1)
    let source: string
    let what: string
    switch (pick(4)) {
      case 0:
        source = s.slice(0, at)
        what = `cut at ${at}`
        break
      case 1:
        source = s.slice(0, at) + s.slice(at + 1)
        what = `without ${at}`
        break
      case 2: {
        const to = Math.min(s.length, at + 1 + pick(12))
        source = s.slice(0, at) + s.slice(to)
        what = `without ${at}..${to}`
        break
      }
      default: {
        const token = TOKENS[pick(TOKENS.length)]
        source = s.slice(0, at) + token + s.slice(at)
        what = `${JSON.stringify(token)} at ${at}`
      }
    }
    extras.push({ name: `${c.name} ${what}`, rule: c.rule, source })
  }
}
writeFileSync(process.argv[2], JSON.stringify(extras))
console.log(`${extras.length} extra cases`)
