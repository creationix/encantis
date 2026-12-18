// do blocks, labelled loops, and break and continue by name (#619): what
// they parse to, what the checker accepts, the paths definite assignment
// follows through them, and the wasm they compile to.

import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { typecheck } from './checker'
import { runTestsOfSource, wasmOfSource, watOfSource } from './test-utils'
import type * as AST from './ast'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  if (parsed.errors.length || !parsed.module) return parsed.errors.map((e) => e.message)
  return typecheck(parsed.module).errors.map((e) => e.message)
}

// The function of a name, as compiled, its layout made one line
function funcWat(source: string, name: string): string {
  const wat = watOfSource(source)
  const start = wat.indexOf(`(func $${name} `)
  let depth = 0
  let end = start
  for (; end < wat.length; end++) {
    if (wat[end] === '(') depth++
    if (wat[end] === ')' && --depth === 0) break
  }
  return wat.slice(start, end + 1).replace(/\s+/g, ' ').replace(/\( /g, '(').replace(/ \)/g, ')')
}

async function passes(source: string): Promise<void> {
  const { failed, ran } = await runTestsOfSource(source)
  expect(failed).toEqual([])
  expect(ran.length).toBeGreaterThan(0)
}

describe('parsing', () => {
  test('a do and a loop take a label, and so do break and continue', () => {
    const { module, errors } = parse('func f() {\n  do a {\n    loop b {\n      break a when true\n      continue b\n    }\n  }\n  do { break }\n}')
    expect(errors).toEqual([])
    const body = ((module!.decls[0] as AST.FuncDecl).body as AST.Block).stmts
    const d = body[0] as AST.DoStmt
    expect(d.kind).toBe('DoStmt')
    expect(d.label?.name).toBe('a')
    const l = d.body.stmts[0] as AST.LoopStmt
    expect(l.label?.name).toBe('b')
    expect((l.body.stmts[0] as AST.BreakStmt).label?.name).toBe('a')
    expect((l.body.stmts[0] as AST.BreakStmt).when).not.toBeNull()
    expect((l.body.stmts[1] as AST.ContinueStmt).label?.name).toBe('b')
    expect((body[1] as AST.DoStmt).label).toBeNull()
  })

  test('a name on the line after a break starts the next statement', () => {
    const { module, errors } = parse('func f(x: u32) {\n  loop {\n    break\n    x = 1\n  }\n}')
    expect(errors).toEqual([])
    const loop = ((module!.decls[0] as AST.FuncDecl).body as AST.Block).stmts[0] as AST.LoopStmt
    expect(loop.body.stmts.map((s) => s.kind)).toEqual(['BreakStmt', 'AssignmentStmt'])
    expect((loop.body.stmts[0] as AST.BreakStmt).label).toBeNull()
    // a comment between is no line of its own
    const commented = parse('func f() {\n  do a {\n    break /* out */ a\n  }\n}')
    expect(commented.errors).toEqual([])
    const inner = (((commented.module!.decls[0] as AST.FuncDecl).body as AST.Block).stmts[0] as AST.DoStmt).body.stmts[0] as AST.BreakStmt
    expect(inner.label?.name).toBe('a')
  })

  test('a name is a label only where it ends the statement: break x = 1 is a break and an assignment', async () => {
    for (const [source, kinds] of [
      ['loop { break x = 1 }', ['BreakStmt', 'AssignmentStmt']],
      ['loop { break f() }', ['BreakStmt', 'ExpressionStmt']],
      ['loop { continue x = 1 }', ['ContinueStmt', 'AssignmentStmt']],
      ['loop { break x }', ['BreakStmt']],
      ['loop { break x when x > 0 }', ['BreakStmt']],
      ['loop { break x // out\n }', ['BreakStmt']],
    ] as const) {
      const { module, errors } = parse(`func f(x: u32) {\n  ${source}\n}`)
      expect(errors).toEqual([])
      const loop = ((module!.decls[0] as AST.FuncDecl).body as AST.Block).stmts[0] as AST.LoopStmt
      expect(loop.body.stmts.map((st) => st.kind)).toEqual([...kinds])
      expect(!!(loop.body.stmts[0] as AST.BreakStmt).label).toBe(kinds.length === 1)
    }
    // as on main, they compile
    await passes(`global log: u32 = 0
func g() { log += 1 }
func f() -> u32 {
  let x: u32 = 0
  loop { break x = 1 }
  loop { break g() }
  for i in 2 { continue x = x + 1 }
  return x
}
test "the statement after the break never runs" {
  assert f() == 0 && log == 0
}`)
  })

  test('do is a keyword', () => {
    expect(errorsOf('func f() {\n  let do = 1\n}')[0]).toContain("'do' is a keyword")
  })
})

describe('checking', () => {
  test('a named break goes to any do or loop around it, a named continue to a loop', () => {
    expect(errorsOf(`func f(n: u32) -> u32 {
  let t: u32 = 0
  loop outer {
    do skip {
      for i in n {
        while t < 3 {
          break skip when i == 1
          continue outer when i == 2
          break outer when i == 3
          t += 1
        }
      }
    }
    break
  }
  return t
}`)).toEqual([])
  })

  test('the errors of a branch, each where it is', () => {
    expect(errorsOf(`func f() {
  do d {
    continue d
    break e
    do d { }
  }
  loop l {
    func g() {
      break l
      continue l
    }
    defer h(if true {
      break l
      1
    } else { 2 })
  }
}
func h(x: u32) {}
func k() {
  break
  do { continue }
  do x { }
  break x
}`)).toEqual([
      "'d' is a do, which has no head to continue to: break d leaves it, and continue goes to the head of a loop",
      "'e' names no do block or loop around this break",
      "'d' already names a do or loop around this one: give this one another name",
      'cannot break out of a nested function',
      'cannot continue out of a nested function',
      'cannot break out of a deferred expression',
      'cannot break outside a loop or do',
      'cannot continue outside a loop: a do has no head to continue to, and break leaves it',
      "'x' names no do block or loop around this break",
    ])
  })

  test('a label is no variable: it shadows none, and one after another may share a name', () => {
    expect(errorsOf(`func f(x: u32) -> u32 {
  do x {
    break x when x == 0
    x += 1
  }
  do x { break x }
  loop x { break x }
  return x
}`)).toEqual([])
  })

  test('an unnamed break in a do inside a defer leaves only the do', () => {
    expect(errorsOf(`func h(x: u32) {}
func f() {
  loop {
    defer h(if true {
      do { break }
      1
    } else { 2 })
    break
  }
}`)).toEqual([])
  })
})

describe('definite assignment', () => {
  test('a variable assigned on every path to a do\'s end, its breaks too, is assigned after it', () => {
    expect(errorsOf(`func f(n: u32) -> u32 {
  let r: u32
  do found {
    for i in n {
      loop {
        if i > 3 {
          r = i
          break found
        }
        break
      }
    }
    r = 0
  }
  return r
}`)).toEqual([])
  })

  test('a break that leaves a do before the assignment leaves the variable unassigned', () => {
    const errors = errorsOf(`func f(n: u32) -> u32 {
  let r: u32
  do found {
    for i in n {
      while i < 9 {
        break found when i == 3
        break
      }
    }
    r = 0
  }
  return r
}`)
    expect(errors).toEqual(["'r' may be unassigned here: assign it on every path before reading it"])
  })

  test('an unnamed break leaves the do, not the loop around it', () => {
    // the break leaves the do with r assigned; the loop is left only by the
    // break after the do, also with r assigned
    expect(errorsOf(`func f(c: bool) -> u32 {
  let r: u32
  loop {
    do {
      r = 1
      break when c
      r = 2
    }
    break
  }
  return r
}`)).toEqual([])
    // the loop is never left before r is assigned... but r is read after
    // the do where the break skipped it
    expect(errorsOf(`func f(c: bool) -> u32 {
  let r: u32
  loop {
    do {
      break when c
      r = 2
    }
    return r
  }
}`)).toEqual(["'r' may be unassigned here: assign it on every path before reading it"])
  })

  test('a loop of no pass, a constant count of 0, takes no path through its breaks', () => {
    expect(errorsOf(`func f() -> u32 {
  let x: u32
  do d {
    for i in 0 { break d }
    x = 1
  }
  return x
}`)).toEqual([])
  })

  test('a named break out of a loop is a path out of it, and a continue by name ends the path', () => {
    expect(errorsOf(`func f(n: u32) -> u32 {
  let r: u32
  loop outer {
    for i in n {
      continue outer when i == 0
      r = i
      break outer
    }
    r = 7
    break
  }
  return r
}`)).toEqual([])
  })

  test('a do left only by a break from a while inside it still ends: the code after it is reached', async () => {
    // As a value, the if's branch needs its tail: the do's end is reached
    // through the break in the while, which is not walked otherwise.
    await passes(`func f(n: u32) -> u32 {
  let v: u32 = if n < 100 {
    do d {
      while n > 0 {
        break d
      }
      return 1
    }
    2
  } else { 3 }
  return v
}
test "the break reaches the tail" {
  assert f(1) == 2
  assert f(0) == 1
}`)
  })
})

describe('compiling', () => {
  test('a do is a block, and a break by name a br or a br_if to it', () => {
    const wat = funcWat(`func f(n: u32) -> u32 {
  let t: u32 = 0
  do d {
    break d when n == 0
    t = 1
    break d
  }
  return t
}`, 'f')
    expect(wat).toContain('(block $d (br_if $d (i32.eq (local.get $n) (i32.const 0))) (local.set $t (i32.const 1)) (br $d))')
  })

  test('an unnamed do is $do, and an unnamed break in it leaves it', () => {
    const wat = funcWat(`func f(c: bool) -> u32 {
  loop {
    do {
      break when c
      return 1
    }
    return 2
  }
}`, 'f')
    expect(wat).toContain('(block $break (loop $continue (block $do (br_if $do (local.get $c))')
  })

  test('a named loop compiles as a loop does, with its labels named', () => {
    const wat = funcWat(`func f(n: u32) -> u32 {
  loop again {
    n += 1
    continue again when n < 5
    break again
  }
  return n
}`, 'f')
    expect(wat).toContain('(block $again.break (loop $again')
    expect(wat).toContain('(br_if $again (i32.lt_u (local.get $n) (i32.const 5)))')
    expect(wat).toContain('(br $again.break)')
    expect(wat).toContain('(br $again)))')
  })

  test('a label is its name: the compiler\'s own labels start with __ or are keywords', () => {
    const wat = funcWat(`func f(n: u32) -> u32 {
  let t: u32 = 0
  for i in n {
    do next {
      for j in i {
        break next when j == 2
      }
      t += 1
    }
  }
  return t
}`, 'f')
    expect(wat).toContain('(loop $__next (block $continue (block $next')
    expect(wat).toContain('(br_if $next (i32.eq (local.get $j) (i32.const 2)))')
  })

  test('a constant count loop with a do in it needs no block of its own', () => {
    const wat = funcWat(`func f() -> u32 {
  let t: u32 = 0
  for i in 4 {
    do {
      break when i == 2
      t += 1
    }
  }
  return t
}`, 'f')
    expect(wat).not.toContain('(block $break')
  })

  test('a constant count loop around an inner loop that breaks only itself needs no block, named or not', async () => {
    const unnamed = 'export func f() -> u32 {\n  let t: u32 = 0\n  for i in 3 {\n    loop { break }\n    t += 1\n  }\n  return t\n}'
    const named = unnamed.replace('loop { break }', 'loop l { break l }')
    // the block the loop has, and none around the for
    expect(funcWat(unnamed, 'f').match(/\(block \$break/g)).toHaveLength(1)
    expect(funcWat(named, 'f')).not.toContain('(block $break')
    expect((await wasmOfSource(unnamed)).length).toBe((await wasmOfSource(named)).length)
  })

  test('a label named like the count of a loop around it is no variable the loop reads again', async () => {
    const named = (label: string) => `export func f(n: u32) -> u32 {\n  let t: u32 = 0\n  for i in n {\n    do ${label} {\n      break ${label} when i == 2\n      t += 1\n    }\n  }\n  return t\n}`
    expect(funcWat(named('n'), 'f')).not.toContain('__tmp')
    expect((await wasmOfSource(named('n'))).length).toBe((await wasmOfSource(named('d'))).length)
  })

  // A named break in any position of a loop body that is not walked for the
  // assignment of variables still reaches the end of its do, where the
  // code that follows needs its tail value (a do in an if's value).
  for (const [where, inner] of [
    ['an assert', 'assert if i == 0 { break d } else { true }'],
    ['an assignment\'s index', 'xs[(if i == 0 { break d } else { 0:u32 }) & 3] = 1'],
    ['an assignment\'s value', 'k = if i == 0 { break d } else { 1 }'],
    ['a condition', 'if (if i == 0 { break d } else { false }) { k = 2 }'],
  ] as const) {
    for (const loop of ['for i in n', 'let i: u32 = 0\n    while i < n']) {
      test(`a break by name in ${where}, in a ${loop.includes('while') ? 'while' : 'for'}`, async () => {
        const [head, cond] = loop.includes('while') ? ['let i: u32 = 0\n    ', 'while i < n'] : ['', 'for i in n']
        await passes(`data xs = mut [0:u32; 4]
func f(n: u32) -> u32 => if n > 0 {
  let k: u32 = 0
  do d {
    ${head}${cond} {
      ${inner}
    }
    return 1
  }
  2
} else { 3 }
test "the break reaches the tail" {
  assert f(1) == 2
  assert f(0) == 3
}`)
      })
    }
  }

  test('a label named like a register of a struct is no read of it: the label changes nothing', async () => {
    await passes(`type P = (p_a: u32, p_b: u32)
func f(c: bool) -> u32 { let p: P = (p_a: 1, p_b: 2)
  do p_p_a { p = (3, if c { break p_p_a } else { 4 }) }
  return p.p_a + p.p_b }
func g(c: bool) -> u32 { let p: P = (p_a: 1, p_b: 2)
  do d { p = (3, if c { break d } else { 4 }) }
  return p.p_a + p.p_b }
func h(c: bool) -> u32 { let p: P = (p_a: 1, p_b: 2)
  p = (p.p_b, p.p_a)
  return p.p_a * 10 + p.p_b }
test "same program, other label" { assert f(true) == g(true) && f(false) == g(false) && h(true) == 21 }`)
  })

  test('breaks and continues by name run, with the deferred calls of what they leave', async () => {
    await passes(`global log: u64 = 0
func note(d: u64) { log = log * 10 + d }

func rows(n: u32) -> u32 {
  let t: u32 = 0
  let passes: u32 = 0
  loop outer {
    passes += 1
    for i in n {
      defer note(1)
      do skip {
        defer note(2)
        break skip when i == 0
        continue outer when i == 1 && passes == 1
        t += i
        break outer when t > 4
      }
    }
    break
  }
  return t
}

test "names" {
  // pass 0 skips, pass 1 goes back to the top, and then 1 + 2 + 3 leaves
  assert rows(9) == 6
  assert log == 212121212121
}`)
  })
})
