import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import type { ArrowBody, AssertStmt, BinaryExpr, CallExpr, EnumDecl, Expr, FuncDecl, ImportDecl, TestDecl } from './ast'

describe('parser', () => {
  describe('parse function', () => {
    test('a standalone expression does not inline the previous module defs', () => {
      expect(parse('def burr = 5').errors).toEqual([])
      const result = parse('burr + 1', { startRule: 'Expr' })
      expect(result.errors).toEqual([])
      expect(result.module).toMatchObject({
        kind: 'BinaryExpr',
        left: { kind: 'IdentExpr', name: 'burr' },
      })
    })

    test('defs from a failed module do not survive a semantic error', () => {
      const failed = parse('def burr = 5\ndef bad = mut missing')
      expect(failed.errors[0]?.shortMessage).toContain('mut goes before a literal')
      expect(parse('burr', { startRule: 'Expr' }).module).toMatchObject({ kind: 'IdentExpr', name: 'burr' })
    })

    test('an imported def does not make a name mutable in the next parse', () => {
      expect(parse('import "./lib" "n" def burr').errors).toEqual([])
      expect(parse('mut burr', { startRule: 'Expr' }).errors[0]?.shortMessage).toContain('mut goes before a literal')
    })

    test('parses empty module', () => {
      const result = parse('')
      expect(result.errors).toHaveLength(0)
      expect(result.module?.kind).toBe('Module')
      expect(result.module?.decls).toHaveLength(0)
    })

    test('parses function declaration', () => {
      const source = `func main() {}`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(1)
      expect(result.module?.decls[0]?.kind).toBe('FuncDecl')
    })

    test('a typed local can wait for its first assignment', () => {
      const result = parse('func f() { let x: u32\n x = 1 }')
      expect(result.errors).toEqual([])
      const body = (result.module?.decls[0] as FuncDecl).body
      expect(body.kind === 'Block' && body.stmts[0]).toMatchObject({ kind: 'LetStmt', type: { name: 'u32' }, value: null })
    })

    test('parses type declaration', () => {
      const source = `type Point = (x: f64, y: f64)`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(1)
      expect(result.module?.decls[0]?.kind).toBe('TypeDecl')
    })

    test('parses global declaration', () => {
      const source = `global counter: i32 = 0`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(1)
      expect(result.module?.decls[0]?.kind).toBe('GlobalDecl')
    })

    test('returns parse errors for invalid syntax', () => {
      const source = `func main( {`
      const result = parse(source)
      expect(result.errors.length).toBeGreaterThan(0)
      expect(result.module).toBeNull()
    })

    test('parses multiple declarations', () => {
      const source = `
        func add(a: i32, b: i32) -> i32 { return a + b }
        func sub(a: i32, b: i32) -> i32 { return a - b }
      `
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(2)
    })
  })

  describe('defs', () => {
    // A def's value is pasted at each use, and -5 is folded into one literal.
    test('negating one use of a def leaves the others alone', () => {
      const result = parse(`
        def k = 5
        def h = 0.5
        func a() -> i32 => -k
        func b() -> i32 => k
        func c() -> f64 => -h
        func d() -> f64 => h
      `)
      expect(result.errors).toHaveLength(0)
      const body = (i: number) => ((result.module?.decls[i] as FuncDecl).body as ArrowBody).expr
      expect(body(2)).toMatchObject({ kind: 'LiteralExpr', value: { kind: 'int', value: -5n } })
      expect(body(3)).toMatchObject({ kind: 'LiteralExpr', value: { kind: 'int', value: 5n } })
      expect(body(4)).toMatchObject({ kind: 'LiteralExpr', value: { kind: 'float', value: -0.5 } })
      expect(body(5)).toMatchObject({ kind: 'LiteralExpr', value: { kind: 'float', value: 0.5 } })
    })

    // A def declared in a test is the test's: the code after the test reads
    // the name as it would without it (before, the def was pasted there too).
    test('a def in a test is pasted in that test only', () => {
      const result = parse(`
        test "t" {
          def q = 3
          assert q == 3
        }
        func f() -> u32 => q
      `)
      expect(result.errors).toHaveLength(0)
      const t = result.module?.decls[0] as TestDecl
      const assertStmt = t.children.find((s) => s.kind === 'AssertStmt') as AssertStmt
      expect((assertStmt.expr as BinaryExpr).left).toMatchObject({ kind: 'LiteralExpr', value: { kind: 'int', value: 3n } })
      expect(((result.module?.decls[1] as FuncDecl).body as ArrowBody).expr).toMatchObject({ kind: 'IdentExpr', name: 'q' })
    })
  })

  describe('comments', () => {
    test('parses source with comments', () => {
      const source = `
        // This is a comment
        func main() {}
      `
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(1)
    })
  })

  describe('enum declarations', () => {
    test('parses simple enum with unit variants', () => {
      const source = `enum Color { Red, Blue, Green }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      expect(result.module?.decls).toHaveLength(1)
      const decl = result.module?.decls[0] as EnumDecl
      expect(decl.kind).toBe('EnumDecl')
      expect(decl.ident).toBe('Color')
      expect(decl.variants).toHaveLength(3)
      expect(decl.variants[0].name).toBe('Red')
      expect(decl.variants[0].fields).toBeNull()
    })

    test('parses enum with payload variants', () => {
      const source = `enum Option { None, Some(value: i32) }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      const decl = result.module?.decls[0] as EnumDecl
      expect(decl.kind).toBe('EnumDecl')
      expect(decl.variants).toHaveLength(2)
      expect(decl.variants[0].name).toBe('None')
      expect(decl.variants[0].fields).toBeNull()
      expect(decl.variants[1].name).toBe('Some')
      expect(decl.variants[1].fields).toHaveLength(1)
    })

    test('parses enum with multiple field variants', () => {
      const source = `enum Color { RGB(r: u8, g: u8, b: u8), Grey(b: u8) }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      const decl = result.module?.decls[0] as EnumDecl
      expect(decl.variants[0].name).toBe('RGB')
      expect(decl.variants[0].fields).toHaveLength(3)
      expect(decl.variants[1].name).toBe('Grey')
      expect(decl.variants[1].fields).toHaveLength(1)
    })

    test('parses enum with positional fields', () => {
      const source = `enum Json { Number(f64), Boolean(bool) }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
      const decl = result.module?.decls[0] as EnumDecl
      expect(decl.variants[0].fields).toHaveLength(1)
    })

    test('the name of an enum and of each variant has its place', () => {
      const source = 'enum Dir { North East }'
      const decl = parse(source).module?.decls[0] as EnumDecl
      expect(source.slice(decl.identSpan.start, decl.identSpan.end)).toBe('Dir')
      expect(decl.variants.map((v) => source.slice(v.span.start, v.span.start + v.name.length))).toEqual(['North', 'East'])
    })

    test('an enum is declared at module level only, and exported by its own name', () => {
      const [dir] = parse('export enum Dir { North }').module!.decls
      expect(dir).toMatchObject({ kind: 'EnumDecl', ident: 'Dir', exported: true, span: { start: 0, end: 25 } })
      expect(parse('export "D" enum Dir { North }').errors).toHaveLength(1)
      expect(parse('func f() { enum Dir { North } }').errors).toHaveLength(1)
      expect(parse('test "t" { enum Dir { North } }').errors).toHaveLength(1)
      expect(parse('enum Color { Rgb() }').errors).toHaveLength(1)
    })
  })

  describe('unit variants as values', () => {
    const expr = (source: string): Expr => {
      const result = parse(source, { startRule: 'Expr' })
      expect(result.errors).toEqual([])
      return result.module as unknown as Expr
    }

    test('a bare capitalised name is a name, in every place a value goes', () => {
      expect(expr('Red')).toMatchObject({ kind: 'IdentExpr', name: 'Red', span: { start: 0, end: 3 } })
      expect(expr('f(Red, 1)')).toMatchObject({ kind: 'CallExpr', args: [{ value: { kind: 'IdentExpr', name: 'Red' } }, {}] })
      expect(expr('(Red, Blue)')).toMatchObject({ kind: 'TupleExpr', elements: [{ value: { kind: 'IdentExpr', name: 'Red' } }, { value: { kind: 'IdentExpr', name: 'Blue' } }] })
      expect(expr('[Red, Grey(7)]')).toMatchObject({ kind: 'ArrayExpr', elements: [{ kind: 'IdentExpr', name: 'Red' }, { kind: 'CallExpr' }] })
      expect(expr('[Red; 8]')).toMatchObject({ kind: 'RepeatExpr', value: { kind: 'IdentExpr', name: 'Red' } })
      expect(expr('d == North')).toMatchObject({ kind: 'BinaryExpr', right: { kind: 'IdentExpr', name: 'North' } })
      expect(expr('if d == North { East } else { West }')).toMatchObject({
        kind: 'IfExpr',
        thenBranch: { stmts: [{ expr: { kind: 'IdentExpr', name: 'East' } }] },
      })
      expect(expr('Solid(Red)')).toMatchObject({ kind: 'CallExpr', callee: { name: 'Solid' }, args: [{ value: { kind: 'IdentExpr', name: 'Red' } }] })
    })

    test('a constructor is still a call', () => {
      expect(expr('Rgb(1, 2, 3)')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'IdentExpr', name: 'Rgb' } })
    })

    test('a unit variant in a let, a return and a global', () => {
      const result = parse('global g: Dir = North\nfunc f() -> Dir {\n  let d = East\n  return d\n}\nfunc h() -> Dir => West')
      expect(result.errors).toEqual([])
    })

    test('a line that starts with ( starts a statement: it does not call the variant before it', () => {
      const result = parse('func f(a: u8) {\n  let c = Red\n  (a)\n}')
      expect(result.errors).toEqual([])
      const body = (result.module?.decls[0] as FuncDecl).body
      expect(body.kind === 'Block' && body.stmts.map((s) => s.kind)).toEqual(['LetStmt', 'ExpressionStmt'])
      expect(body.kind === 'Block' && body.stmts[0]).toMatchObject({ kind: 'LetStmt', value: { kind: 'IdentExpr', name: 'Red' } })
    })

    test('nor a call before it: (a, b) = v on the next line assigns', () => {
      const result = parse('func f() {\n  let (a, b) = g()\n  (a, b) = (b, a)\n}')
      expect(result.errors).toEqual([])
      const body = (result.module?.decls[0] as FuncDecl).body
      expect(body.kind === 'Block' && body.stmts.map((s) => s.kind)).toEqual(['LetStmt', 'PatternAssign'])
    })

    test('a type name is the receiver of a method call', () => {
      expect(expr('Point.size()')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'MemberExpr', object: { kind: 'IdentExpr', name: 'Point' } } })
      expect(expr('Red.light()')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'MemberExpr', object: { kind: 'IdentExpr', name: 'Red' } } })
    })

    test('variant patterns say where their names are written', () => {
      const source = 'if let Red = c { 0 } elif let Rgb(r:, g: x) = c { 1 } elif let Gray(_) = c { 2 }'
      type Pattern = { span?: { start: number; end: number }; elements?: { span?: { start: number; end: number } }[] }
      const chain = expr(source) as unknown as { pattern: Pattern; elifs: { pattern: Pattern }[] }
      const at = (s?: { start: number; end: number }) => (s ? source.slice(s.start, s.end) : null)
      expect(at(chain.pattern.span)).toBe('Red')
      expect(at(chain.elifs[0].pattern.span)).toBe('Rgb')
      expect(chain.elifs[0].pattern.elements?.map((e) => at(e.span))).toEqual(['r', 'g'])
      expect(chain.elifs[1].pattern.elements?.map((e) => at(e.span))).toEqual([null])
    })

    test('_ stands where a pattern takes a name', () => {
      for (const body of ['if let _ = p { }', 'if c { } elif let _ = p { }', 'let (x: _, y:) = q', '(x: _, y:) = q', 'for _ in 3 { }']) {
        expect(parse(`func f() { ${body} }`).errors).toEqual([])
      }
      expect(parse('func f() { if let _x = p { } }').errors).toHaveLength(1)
    })

    test('a part of a variant pattern is a name or _', () => {
      for (const part of ['0', '(a, b)', 'Rgb(r)', 'x: 0']) {
        expect(parse(`func f(c: Color) { if let Gray(${part}) = c { } }`).errors).toHaveLength(1)
      }
    })
  })

  describe('if-let expressions', () => {
    test('parses if-let with variant pattern', () => {
      const source = `func test(c: Color) { if let RGB(r, g, b) = c { r } }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
    })

    test('parses if-let with else branch', () => {
      const source = `func test(opt: Option) { if let Some(x) = opt { x } else { 0 } }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
    })

    test('parses if-let with elif-let', () => {
      const source = `func test(c: Color) { if let RGB(r, g, b) = c { r } elif let Grey(b) = c { b } else { 0 } }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
    })


    test('parses mixed if and elif-let', () => {
      const source = `func test(c: Color, x: bool) { if x { 1 } elif let RGB(r, g, b) = c { r } else { 0 } }`
      const result = parse(source)
      expect(result.errors).toHaveLength(0)
    })
  })

  describe('comptime parameters', () => {
    const paramsOf = (source: string) => {
      const result = parse(source)
      expect(result.errors).toEqual([])
      const decl = result.module?.decls[0] as FuncDecl
      if (decl.signature.input.kind !== 'CompositeType') throw new Error('expected a parameter list')
      return decl.signature.input.fields
    }
    const parses = (source: string) => parse(source).errors.length === 0

    test('comptime T: type is a comptime field of type `type`', () => {
      const [t, a] = paramsOf('func max(comptime T: type, a: T, b: T) -> T => a')
      expect(t).toMatchObject({ kind: 'Field', comptime: true, ident: 'T', type: { kind: 'TypeType' } })
      expect(a).toMatchObject({ kind: 'Field', ident: 'a', type: { kind: 'TypeRef', name: 'T' } })
      expect('comptime' in a).toBe(false)
    })

    test('a type parameter says where its name stands, whatever lies between the keyword and it', () => {
      const source = 'func max(comptime  /* any */ T: type, a: T, b: T) -> T => a'
      const [t, a] = paramsOf(source)
      // The field begins at the keyword: an ordinary one begins with its name.
      expect(t.span.start).toBe(source.indexOf('comptime'))
      expect(t.identSpan).toEqual({ start: source.indexOf('T:'), end: source.indexOf('T:') + 1 })
      expect(a.span.start).toBe(source.indexOf('a:'))
      expect('identSpan' in a).toBe(false)
    })

    test('a type parameter names one class; classes joined by + parse, for the checker to explain', () => {
      const [one] = paramsOf('func f(comptime T: int, x: T) -> T => x')
      expect(one).toMatchObject({ comptime: true, ident: 'T', type: { kind: 'TypeType', class: 'int' } })
      expect('joined' in one.type).toBe(false)
      const [joined] = paramsOf('func f(comptime T: int + ord, x: T) -> T => x')
      expect(joined).toMatchObject({ comptime: true, ident: 'T', type: { kind: 'TypeType', joined: ['int', 'ord'] } })
      expect('class' in joined.type).toBe(false)
    })

    test('a comptime parameter may stand anywhere in the list', () => {
      const fields = paramsOf('func at(xs: []T, comptime T: type, i: u32) -> T => xs.ptr[i]')
      expect(fields.map(f => f.comptime === true)).toEqual([false, true, false])
    })

    test('a comptime parameter of another type parses', () => {
      const [, , before] = paramsOf('func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }')
      expect(before).toMatchObject({ comptime: true, ident: 'before', type: { kind: 'FuncType' } })
      const [n] = paramsOf('func f(comptime n: u32) -> u32 => 0')
      expect(n).toMatchObject({ comptime: true, ident: 'n', type: { kind: 'PrimitiveType', name: 'u32' } })
    })

    test('a comptime function parameter says where its name stands, as a type parameter does', () => {
      const source = 'func twice(comptime T: type, comptime /* f, the step */ f: (T) -> T, x: T) -> T => f(f(x))'
      const [, f] = paramsOf(source)
      expect(f.span.start).toBe(source.indexOf('comptime /*'))
      expect(f.identSpan).toEqual({ start: source.indexOf('f: (T)'), end: source.indexOf('f: (T)') + 1 })
    })

    test('the two near misses parse, for the checker to explain', () => {
      const [lower] = paramsOf('func f(comptime t: type) -> u32 => 0')
      expect(lower).toMatchObject({ comptime: true, ident: 't', type: { kind: 'TypeType' } })
      const [bare] = paramsOf('func f(T: type, a: T) -> u32 => 0')
      expect(bare).toMatchObject({ ident: 'T', type: { kind: 'TypeType' } })
      expect('comptime' in bare).toBe(false)
    })

    test('comptime is written in a parameter list and nowhere else', () => {
      expect(parses('type P = (comptime T: type, x: T)')).toBe(false)
      expect(parses('func f(a: u32) -> (comptime T: type) => a')).toBe(false)
      expect(parses('func f(g: (comptime T: type) -> u32) -> u32 => 0')).toBe(false)
      expect(parses('enum E { A(comptime T: type) }')).toBe(false)
    })

    test('`type` is not a type outside a comptime parameter', () => {
      expect(parses('func f(t: type) -> u32 => 0')).toBe(false)
      expect(parses('func f() { let t: type = 1 }')).toBe(false)
    })

    test('comptime is a reserved word', () => {
      expect(parses('func comptime(a: i32) -> i32 => a')).toBe(false)
      expect(parses('func f(comptime: i32) -> i32 => comptime')).toBe(false)
    })

    test('an import item takes the same parameter list', () => {
      expect(parses('import "./lib" "max" func max(comptime T: type, a: T, b: T) -> T')).toBe(true)
    })

    test('a generic type is imported as the function it is', () => {
      const result = parse('import "./containers" (\n  "Vec" func Vec(comptime T: type) -> type\n  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)\n)')
      expect(result.errors).toEqual([])
      const [vecType, vec] = (result.module?.decls[0] as ImportDecl).items
      expect(vecType).toMatchObject({ name: 'Vec', item: { kind: 'ImportTypeFunc', ident: 'Vec', params: [{ comptime: true, ident: 'T', type: { kind: 'TypeType' } }] } })
      expect(vec.item).toMatchObject({ kind: 'ImportFunc', ident: 'vec', signature: { output: { kind: 'PointerType', pointee: { kind: 'TypeApply', name: 'Vec' } } } })
      // Two type parameters; and parameters a generic type could not be
      // declared with, which the import writes and nothing compares (as for
      // any source import's signature)
      expect(parses('import "./m" "Map" func Map(comptime K: type, comptime V: type) -> type')).toBe(true)
      expect(parses('import "./m" "Vec" func Vec(comptime t: type) -> type')).toBe(true)
      expect(parses('import "./m" "Vec" func Vec(n: u32) -> type')).toBe(true)
    })

    test('an imported generic type has no body, and an ordinary import no capital', () => {
      expect(parses('import "./m" "Vec" func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)')).toBe(false)
      expect(parses('import "./m" "Vec" func Vec(comptime T: type) -> u32')).toBe(false)
      expect(parses('import "./m" "vec" func vec(comptime T: type) -> type')).toBe(false)
    })

    test('signatures without comptime parse as before', () => {
      const ast = (source: string) => {
        const result = parse(source)
        expect(result.errors).toEqual([])
        return (result.module?.decls[0] as FuncDecl).signature
      }
      expect(ast('func Point -> Point => p').input).toMatchObject({ kind: 'TypeRef', name: 'Point' })
      expect(ast('func (a: i32, b: i32) -> i32 => a').input).toMatchObject({ kind: 'CompositeType' })
      expect(ast('func f(i32, i32) -> i32 => 0').input).toMatchObject({
        kind: 'CompositeType',
        fields: [{ ident: null, type: { name: 'i32' } }, { ident: null, type: { name: 'i32' } }],
      })
      expect(ast('func f() { }').input).toMatchObject({ kind: 'CompositeType', fields: [] })
      expect(ast('func f(p: Point) { }').input).toMatchObject({ fields: [{ ident: 'p', type: { kind: 'TypeRef' } }] })
      expect(ast('func f(Point) { }').input).toMatchObject({ fields: [{ ident: null, type: { kind: 'TypeRef' } }] })
    })
  })

  describe('type arguments', () => {
    const firstArg = (source: string): Expr => {
      const result = parse(source, { startRule: 'Expr' })
      expect(result.errors).toEqual([])
      const value = (result.module as unknown as CallExpr).args[0].value
      if (!value) throw new Error('expected an argument value')
      return value
    }

    test('a type that cannot start an expression is a TypeExpr', () => {
      expect(firstArg('first([]u8, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType' } })
      expect(firstArg('first(*mut Pt, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'PointerType', mutable: true } })
      expect(firstArg('first(?*Pt, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'PointerType', optional: true } })
      expect(firstArg('first([*]u8, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType', manyPointer: true } })
      expect(firstArg('first([4]u8, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType', size: 4 } })
      expect(firstArg('first(u8#16, ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'PrimitiveType', max: 16n } })
      expect(firstArg('apply((u32) -> u32, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'FuncType' } })
      expect(firstArg('apply(u32 -> u32, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'FuncType' } })
    })

    test('a TypeExpr spans the type', () => {
      expect(firstArg('first( []u8 , ps)').span).toEqual({ start: 7, end: 11 })
    })

    test('a type that is also an expression stays one', () => {
      expect(firstArg('max(u32, a, b)')).toMatchObject({ kind: 'IdentExpr', name: 'u32' })
      // A capitalised name is an expression, as a unit variant (Red) is:
      // the checker reads a type's name as a type where a type is wanted.
      expect(firstArg('first(Pt, ps)')).toMatchObject({ kind: 'IdentExpr', name: 'Pt' })
      expect(firstArg('only(Pt)')).toMatchObject({ kind: 'IdentExpr', name: 'Pt' })
      expect(firstArg('first((i32, i32), ps)')).toMatchObject({ kind: 'TupleExpr' })
      expect(firstArg('f(Point(1, 2), x)')).toMatchObject({ kind: 'CallExpr', callee: { name: 'Point' } })
      expect(firstArg('f([], x)')).toMatchObject({ kind: 'ArrayExpr', elements: [] })
      expect(firstArg('f([4], x)')).toMatchObject({ kind: 'ArrayExpr', elements: [{ kind: 'LiteralExpr' }] })
      expect(firstArg('f([4, 5], x)')).toMatchObject({ kind: 'ArrayExpr' })
    })

    test('types inside a tuple argument are TypeExprs where they cannot be expressions', () => {
      expect(firstArg('first((Pt, u32), ps)')).toMatchObject({
        kind: 'TupleExpr',
        elements: [{ value: { kind: 'IdentExpr', name: 'Pt' } }, { value: { kind: 'IdentExpr', name: 'u32' } }],
      })
      expect(firstArg('first(([]u8, u32), ps)')).toMatchObject({
        kind: 'TupleExpr',
        elements: [{ value: { kind: 'TypeExpr' } }, { value: { kind: 'IdentExpr', name: 'u32' } }],
      })
    })

    // An argument is tried as an expression before it is tried as a function
    // type, which is what keeps parsing as fast as it was. These are the forms
    // where the order of the alternatives decides what is read.
    test('trying an expression first does not change what is a type', () => {
      // An array type applied to a parenthesised type is not a called array literal.
      expect(firstArg('first([](i32, i32), ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType' } })
      expect(firstArg('first([4](q: i32, r: i32), ps)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType', size: 4 } })
      // A function type whose input alone reads as an expression, or as a type argument
      expect(firstArg('apply((a: i32) -> i32, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'FuncType' } })
      // A prefix type takes the whole function type: a slice of functions
      expect(firstArg('apply([]u8 -> u32, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'IndexedType', element: { kind: 'FuncType' } } })
      expect(firstArg('apply(Pt -> Pt, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'FuncType' } })
      expect(firstArg('apply((u32) -> (u32) -> u32, f)')).toMatchObject({ kind: 'TypeExpr', type: { kind: 'FuncType' } })
      expect(firstArg('f((x), y)')).toMatchObject({ kind: 'TupleExpr' })
    })

    test('a type that may be an expression is tried only after an expression', async () => {
      // Tried first, every argument and every element of a tuple was parsed as
      // a type before it was parsed as what it is, and a file without one
      // generic took a quarter longer to parse (a third, for one full of
      // tuples). The order is all there is to pin: a timing would not be stable.
      const grammar = await Bun.file(new URL('./encantis-grammar.ohm', import.meta.url)).text()
      const rule = grammar.slice(grammar.indexOf('\n  Arg = '), grammar.indexOf('\n  TypeLit = '))
      expect([...rule.matchAll(/-- (\w+)/g)].map(m => m[1])).toEqual([
        'numbers', 'named', 'shorthand', 'type', 'atom', 'positional', 'otherType', 'unfinished',
      ])
    })

    test('an argument that is neither is reported where it goes wrong', () => {
      const error = (source: string) => parse(source, { startRule: 'Expr' }).errors.map(e => e.message.split('\n')[0])
      expect(error('f(a b)')).toEqual(['Line 1, col 5:'])
      expect(error('f([]u8 x)')).toEqual(['Line 1, col 8:'])
      // After a type that is no expression comes a comma or the parenthesis.
      expect(error('f((at: Pt, n: u8) x)')).toEqual(['Line 1, col 19:'])
    })

    test('a struct type written in place is a type argument', () => {
      // Its field types are not all expressions, so it is no expression: it
      // is read as the type it is, as after a colon.
      const fields = (source: string) => {
        const result = parse(source, { startRule: 'Expr' })
        expect(result.errors).toEqual([])
        const arg = (result.module as unknown as { args: { value: { kind: string; type?: { kind: string; fields: { ident: string | null }[] } } }[] }).args[0]
        expect(arg.value.kind).toBe('TypeExpr')
        return arg.value.type?.fields.map(f => f.ident)
      }
      expect(fields('size((at: *Pt, n: u8))')).toEqual(['at', 'n'])
      expect(fields('pick((name: []u8, at: Pt), a, b)')).toEqual(['name', 'at'])
      // One that is also an expression stays an expression: the checker
      // reads it as a type where the parameter is one. (p: ?*Node) is the
      // name p given a type, in parentheses.
      const kind = (source: string) => (parse(source, { startRule: 'Expr' }).module as unknown as { args: { value: { kind: string } }[] }).args[0].value.kind
      expect(kind('pick((q: i32, r: i32), a, b)')).toBe('TupleExpr')
      expect(kind('size((at: Pt, n: u8))')).toBe('TupleExpr')
      expect(kind('pick((*u8, u32), a, b)')).toBe('TupleExpr')
      expect(kind('id((p: ?*Node), v)')).toBe('GroupExpr')
    })

    test('a named argument takes a value: a capitalised name is one', () => {
      // T is an expression (a unit variant, or a type's name, which the
      // checker refuses as a value); a type that is no expression is not.
      expect(parse('f(x: T)', { startRule: 'Expr' }).errors).toHaveLength(0)
      expect(parse('f(x: []u8)', { startRule: 'Expr' }).errors).toHaveLength(1)
    })

    test('a cast to a named type does not swallow a parenthesis on the next line', () => {
      const result = parse('func f(x: u32) -> u32 {\n  let y = x as Meters\n  (y)\n}')
      expect(result.errors).toEqual([])
      const body = (result.module?.decls[0] as FuncDecl).body
      expect(body.kind === 'Block' && body.stmts.length).toBe(2)
    })
  })

  describe('conversion keywords', () => {
    test('all four are reserved and take a type', () => {
      for (const op of ['as', 'to', 'asbits', 'within']) {
        for (const source of [`func ${op}() {}`, `func f() { let ${op} = 1 }`, `type P = (${op}: u32)`, `func f() { p.${op} }`]) {
          expect(parse(source).errors[0]?.shortMessage).toBe(`'${op}' is a keyword: choose another name`)
        }
        for (const target of ['i8', 'u64', 'f32', 'Count', 'T', 'u32#8', 'bool', '*u8', '[*]mut u8', '[]u32', '(T)']) {
          const result = parse(`x ${op} ${target}`, { startRule: 'Expr' })
          expect(result.errors).toEqual([])
          expect(result.module).toMatchObject({ kind: 'CastExpr', op })
        }
      }
    })

    test('bits and clamp are ordinary names', () => {
      expect(parse('func clamp(bits: u32) -> u32 => bits').errors).toEqual([])
      for (const name of ['bits', 'clamp']) {
        expect(parse(`x ${name} u32`, { startRule: 'Expr' }).errors).not.toHaveLength(0)
      }
    })
  })

  describe('members named like a primitive type', () => {
    const expr = (source: string): Expr => {
      const result = parse(source, { startRule: 'Expr' })
      expect(result.errors).toEqual([])
      return result.module as unknown as Expr
    }

    test('a name that only starts like one is a field or a method', () => {
      expect(expr('s.boolish')).toMatchObject({ kind: 'MemberExpr', member: { kind: 'field', name: 'boolish' } })
      expect(expr('v.u32s()')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'MemberExpr', member: { kind: 'field', name: 'u32s' } } })
      expect(expr('p.i8_le')).toMatchObject({ kind: 'MemberExpr', member: { kind: 'field', name: 'i8_le' } })
      expect(expr('p.f64x')).toMatchObject({ kind: 'MemberExpr', member: { kind: 'field', name: 'f64x' } })
    })

    test('the whole name is still a type pun', () => {
      const pun = (name: string) => ({ kind: 'MemberExpr', member: { kind: 'type', type: { kind: 'PrimitiveType', name } } })
      expect(expr('p.u32')).toMatchObject(pun('u32'))
      expect(expr('p.u8[4]')).toMatchObject({ kind: 'IndexExpr', object: pun('u8') })
      expect(expr('p.u32 - 1')).toMatchObject({ kind: 'BinaryExpr', op: '-', left: pun('u32') })
      expect(expr('p.u32.u8')).toMatchObject({ kind: 'MemberExpr', object: pun('u32'), member: { kind: 'type' } })
      expect(expr('p. u32')).toMatchObject(pun('u32'))
    })

    test('a name that starts like a type is one member, as it is one identifier anywhere', () => {
      // docs/grammar.md: the name after a dot follows the identifier rule.
      expect(expr('x.u32_count')).toMatchObject({ kind: 'MemberExpr', member: { kind: 'field', name: 'u32_count' } })
      expect(expr('p.bool_ish')).toMatchObject({ kind: 'MemberExpr', member: { kind: 'field', name: 'bool_ish' } })
      expect(expr('v.u32_count()')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'MemberExpr', member: { kind: 'field', name: 'u32_count' } } })
    })

    test('a - after a member is a subtraction, spaced or not', () => {
      expect(expr('p.u32-1')).toMatchObject({ kind: 'BinaryExpr', op: '-', left: { kind: 'MemberExpr', member: { kind: 'type' } } })
      expect(expr('s.len-1')).toMatchObject({ kind: 'BinaryExpr', op: '-', left: { kind: 'MemberExpr', member: { kind: 'field', name: 'len' } } })
      expect(expr('x.a-b')).toMatchObject({ kind: 'BinaryExpr', op: '-', left: { kind: 'MemberExpr', member: { name: 'a' } }, right: { kind: 'IdentExpr', name: 'b' } })
    })

    test('a type pun does not take the next line for the rest of its name', () => {
      const result = parse('func f(p: *u8) -> u32 {\n  let a = p.u32\n  seen(a)\n  return 1\n}')
      expect(result.errors).toEqual([])
      const body = (result.module?.decls[0] as FuncDecl).body
      expect(body.kind === 'Block' && body.stmts.length).toBe(3)
      expect(body.kind === 'Block' && body.stmts[0]).toMatchObject({ value: { kind: 'MemberExpr', member: { kind: 'type' } } })
    })

    test('the same holds where the member is assigned', () => {
      const target = (source: string) => {
        const result = parse(`func f(p: *mut S) { ${source} }`)
        expect(result.errors).toEqual([])
        const body = (result.module?.decls[0] as FuncDecl).body
        return body.kind === 'Block' ? body.stmts[0] : null
      }
      expect(target('p.u32s = 1')).toMatchObject({ kind: 'AssignmentStmt', target: { member: { kind: 'field', name: 'u32s' } } })
      expect(target('p.u32 = 1')).toMatchObject({ kind: 'AssignmentStmt', target: { member: { kind: 'type' } } })
      expect(target('p.u32_1 = 1')).toMatchObject({ kind: 'AssignmentStmt', target: { member: { kind: 'field', name: 'u32_1' } } })
    })

    test('a literal with its type written is a receiver only in parentheses', () => {
      // After the colon comes a type, and u32.double() is none.
      expect(parse('4:u32.double()', { startRule: 'Expr' }).errors).not.toEqual([])
      expect(expr('(4:u32).double()')).toMatchObject({ kind: 'CallExpr', callee: { kind: 'MemberExpr', member: { kind: 'field', name: 'double' } } })
    })

    test('the editor colours a type pun where the parser reads one', async () => {
      const grammar = await Bun.file(new URL('../extension/encantis.tmlanguage.json', import.meta.url)).json()
      const patterns: { name: string; match: string }[] = grammar.repository.variables.patterns
      const rule = patterns.find((p) => p.name === 'punctuation.accessor.typepun.encantis')
      const pun = (source: string) => (rule ? new RegExp(rule.match).exec(source)?.[0] ?? null : 'no rule')
      expect(pun('p.u32')).toBe('.u32')
      expect(pun('p.u32 - 1')).toBe('.u32')
      expect(pun('p.u32-1')).toBe('.u32')
      expect(pun('p.u32_1')).toBeNull()
      expect(pun('p.u32_count')).toBeNull()
      expect(pun('s.boolish')).toBeNull()
      expect(pun('v.u32s()')).toBeNull()
      expect(pun('p.i8_le')).toBeNull()
    })
  })
})

describe('how deep source may nest', () => {
  const nested = (source: string) => parse(source).errors.map((e) => ({ at: e.span.start, message: e.shortMessage }))
  const deep = (at: number) => [{ at, message: 'nested more than 128 deep' }]
  const fn = 'export func f(a: i32) -> i32 => '

  test('128 levels of brackets or prefixes parse, and one more is an error where it goes deeper', () => {
    expect(nested(`${fn}${'('.repeat(128)}a${')'.repeat(128)}`)).toEqual([])
    expect(nested(`${fn}${'('.repeat(129)}a${')'.repeat(129)}`)).toEqual(deep(fn.length + 128))
    // A prefix lasts until its operand, also one before a bracket
    expect(nested(`${fn}${'- '.repeat(128)}a`)).toEqual([])
    expect(nested(`${fn}${'-('.repeat(65)}a${')'.repeat(65)}`)).toEqual(deep(fn.length + 128))
    const slices = `export func f(p: ${'[]'.repeat(129)}u8) -> u32 => 1`
    // The 128th [] is one level deeper than the parentheses around it
    expect(nested(slices)).toEqual(deep(slices.indexOf('[]') + 127 * 2))
    const applied = `func V(comptime T: type) -> type => (p: [*]mut T)\nexport func f(p: *${'V('.repeat(150)}u8${')'.repeat(150)}) -> u32 => 1`
    expect(nested(applied)[0].message).toBe('nested more than 128 deep')
    // Inside a template literal's ${ }
    expect(nested(`${fn}\`x\${${'('.repeat(128)}a${')'.repeat(128)}}y\``)[0].message).toBe('nested more than 128 deep')
  })

  test('what follows one another does not nest', () => {
    expect(nested(`${fn}${Array(3000).fill('a').join(' + ')}`)).toEqual([])
    expect(nested(`${fn}${Array(300).fill('(a)').join(' - ')}`)).toEqual([])
    expect(nested(`export func f(p: [*][300]u8) -> u8 => p${'[0]'.repeat(300)}`.replace('[*][300]u8', '[*]u8'))).toEqual([])
    expect(nested(`${'func g() {}\n'.repeat(300)}`)).toEqual([])
    expect(nested(`${fn}${'"(((" + '.repeat(300)}a // ${'('.repeat(300)}\n`)).toEqual([])
  })
})

// Nested functions (reference 3.4): `func` is a statement in any block.
describe('nested functions', () => {
  const bodyOf = (source: string): FuncDecl => {
    const result = parse(source)
    expect(result.errors).toEqual([])
    return result.module?.decls[0] as FuncDecl
  }
  const stmts = (decl: FuncDecl) => (decl.body.kind === 'Block' ? decl.body.stmts : [])

  test('a func statement in a body is a FuncDecl among its statements', () => {
    const f = bodyOf(`func f(n: u32) -> u32 {
  func g(x: u32) -> u32 => x + n
  func h(x: u32) -> u32 { return x }
  return g(h(n))
}`)
    const [g, h] = stmts(f)
    expect(g.kind).toBe('FuncDecl')
    expect((g as FuncDecl).ident).toBe('g')
    expect((g as FuncDecl).body.kind).toBe('ArrowBody')
    expect(h.kind).toBe('FuncDecl')
    expect((h as FuncDecl).ident).toBe('h')
  })

  test('in every kind of block, and in a nested function', () => {
    const f = bodyOf(`func f(n: u32) -> u32 {
  if n > 1 { func a() { } } elif n > 0 { func b() { } } else { func c() { } }
  for i in n { func d() { } }
  while n > 0 { func e() { } }
  loop { func k() { } }
  let v = if n == 0 { func m() { } } else { }
  func outer() { func inner() { func deepest() { } } }
  return 0
}`)
    const names: string[] = []
    const visit = (node: unknown) => {
      if (Array.isArray(node)) return node.forEach(visit)
      if (!node || typeof node !== 'object') return
      const n = node as { kind?: string; ident?: string }
      if (n.kind === 'FuncDecl' && n.ident !== 'f') names.push(n.ident as string)
      for (const [k, v] of Object.entries(node)) if (k !== 'span') visit(v)
    }
    visit(f)
    expect(names).toEqual(['a', 'b', 'c', 'd', 'e', 'k', 'm', 'outer', 'inner', 'deepest'])
  })

  test('the generic forms parse in a body, for the checker to refuse', () => {
    const f = bodyOf(`func f() {
  func(x: u32) -> u32 => x + 1
  func pick(comptime T: type, a: T) -> T => a
  func Box(comptime T: type) -> type => (v: T)
}`)
    expect(stmts(f).map((s) => s.kind)).toEqual(['FuncDecl', 'FuncDecl', 'TypeFuncDecl'])
    expect((stmts(f)[0] as FuncDecl).ident).toBeNull()
  })

  test('return on the line before a func is a bare return', () => {
    const f = bodyOf(`func f() {
  return
  func g() { }
}`)
    expect(stmts(f).map((s) => s.kind)).toEqual(['ReturnStmt', 'FuncDecl'])
  })
})

// What a syntax error says where the source writes a function Encantis does
// not have (P1 to P6 of the reference's list); every other syntax error keeps
// the parser's list of what it expected.
describe('unsupported function syntax', () => {
  const first = (source: string) => parse(source).errors[0]
  const lambda = 'there are no lambdas: declare a nested function'
  const cases: [string, string, string][] = [
    ['|x| (P1)', `func f(xs: []u32, n: u32) -> u32 => xs.count(|x| x > n)`, lambda],
    ['|a, b| with types (P1)', `func f(xs: []u32) -> u32 => xs.sort(|a: u32, b: u32| a < b)`, lambda],
    ['|| (P1)', `func f(xs: []u32) -> bool => xs.any(|| true)`, lambda],
    ['(x) => (P2)', `func f(xs: []u32, n: u32) -> u32 => xs.count((x) => x > n)`, lambda],
    ['x => (P2)', `func f(xs: []u32) -> bool => xs.any(x => x > 1)`, lambda],
    ['(a, b) => (P2)', `func f(xs: []u32) -> u32 => xs.sort((a, b) => a < b)`, lambda],
    ['x => in a condition (P2)', `func f(xs: []u32) {\n  if any(xs, x => x > 1) { }\n}`, lambda],
    ['(x) => after a whole if (P2)', `func f(c: bool) {\n  if c { } else { }\n  let g = (x) => x\n}`, lambda],
    ['(x: u32) -> u32 => (P3)', `func f() -> u32 {\n  let g = (x: u32) -> u32 => x + 1\n  return 0\n}`, lambda],
    ['fn as a statement (P4)', `func f(n: u32) -> u32 {\n  fn twice(x: u32) -> u32 { x * 2 }\n  return twice(n)\n}`, 'a function is declared with func'],
    ['fn(x) { } as an argument (P4)', `func f(xs: []u32) -> bool => xs.any(fn(x) { x > 1 })`, 'a function is declared with func'],
    ['fn at module level (P4)', `fn twice(x: u32) -> u32 { x * 2 }`, 'a function is declared with func'],
    ['func as an argument (P5)', `func f(xs: []u32, n: u32) -> u32 => xs.count(func(x: u32) -> bool => x > n)`, 'a function is not a value'],
    ['func after => (P5)', `func f() -> u32 => func g() -> u32 => 1`, 'a function is not a value'],
    ['export in a body (P6)', `func f(n: u32) -> u32 {\n  export func twice(x: u32) -> u32 => x * 2\n  return twice(n)\n}`, 'export is written at module level'],
    ['export in a test (P6)', `test "t" {\n  export func g() { }\n}`, 'export is written at module level'],
  ]
  for (const [name, source, message] of cases) {
    test(name, () => {
      const error = first(source)
      expect(error?.shortMessage.startsWith(message)).toBe(true)
      // The place and the source line stay; the list of what was expected goes.
      expect(error?.message).toContain(message)
      expect(error?.message).toMatch(/^Line \d+, col \d+:/)
      expect(error?.message).not.toContain('Expected')
    })
  }

  test('the position is where the parser failed', () => {
    expect(first(`func f(xs: []u32, n: u32) -> u32 => xs.count(|x| x > n)`)?.span.start).toBe(45)
    expect(first(`func f(xs: []u32, n: u32) -> u32 => xs.count((x) => x > n)`)?.span.start).toBe(49)
  })

  const kept: [string, string][] = [
    ['a call of a function named fn on a broken line', `func f() -> u32 => fn(1) + )`],
    ['the typo a | | b', `func f(a: u32, b: u32) -> u32 => a | | b`],
    ['export export at module level', `export export func f() {}`],
    ['a missing parenthesis', `func main( {`],
    ['export of something that is not a function in a body', `func f(x: u32) -> u32 {\n  let y = x\n  export y\n}`],
    ['a call of the file\'s function fn after (', `func fn(x: u32) -> u32 => x\nfunc g(x: u32) -> u32 => x\nfunc f(x: u32) -> u32 => g(fn(x) + )`],
    ['a call of the file\'s function fn as a statement', `func fn(x: u32) -> u32 => x\nfunc f(x: u32) -> u32 {\n  fn(x) +* 2\n}`],
  ]
  for (const [name, source] of kept) {
    test(`${name} keeps the parser's message`, () => {
      const error = first(source)
      expect(error?.message).toContain('Expected')
      expect(error?.message).not.toContain('function')
    })
  }

  describe('a body that is not closed (rule 0)', () => {
    const missing = (line: number) => `Expected "}": the body that starts at line ${line} does not end before this declaration`
    test('the functions after it would be nested ones: at the first of them', () => {
      const error = first(`func a() -> u32 {\n  let x: u32 = 1\n  return x\n\nfunc b() -> u32 => 1\nfunc c() -> u32 => 2\n`)
      expect(error?.shortMessage).toBe(missing(1))
      expect(error?.span.start).toBe(`func a() -> u32 {\n  let x: u32 = 1\n  return x\n\n`.length)
      expect(error?.message).toBe(`Line 5, col 1:\n  4 | \n> 5 | func b() -> u32 => 1\n      ^\n  6 | func c() -> u32 => 2\n${missing(1)}`)
    })

    test('at an export at the start of a line', () => {
      expect(first(`func a() -> u32 {\n  return 1\n\nexport func b() -> u32 => 1\n`)?.shortMessage).toBe(missing(1))
      const source = `// a\nfunc a(x: u32) -> u32 {\n  if x > 1 {\n    return 2\n  }\n  return x\nexport func b() -> u32 => 1\nfunc c() -> u32 => b()\n`
      const error = first(source)
      expect(error?.shortMessage).toBe(missing(2))
      expect(error?.span.start).toBe(source.indexOf('export'))
    })

    test('braces in comments and strings do not count', () => {
      const source = `func a() -> u32 {\n  // }\n  let s = "}"\n  let t = "{"\n  return 1\nfunc b() -> u32 => 1\n`
      expect(first(source)?.shortMessage).toBe(missing(1))
    })

    test('not where the error is inside the body, or the line is indented', () => {
      expect(first(`func a() -> u32 {\nfunc b() -> u32 => 1\nreturn b(\n}\n`)?.message).not.toContain('does not end')
      expect(first(`func a() -> u32 {\n  func b() -> u32 => 1\n  return b()\n`)?.message).not.toContain('does not end')
    })
  })
})

// What a syntax error says where the source writes a form the language no
// longer has (#394): what is written instead.
describe('removed forms', () => {
  const said = (source: string) => {
    const errors = parse(source).errors
    return errors[0]?.shortMessage ?? errors[0]?.message
  }
  const cases: [string, string, string][] = [
    ['a host type', 'type Canvas = host', 'host types (type X = host) were removed'],
    ['i128', 'func f(a: i128) -> u8 => 1', 'i128 was removed: the wide integers are unsigned, u128, u256 and u512'],
    ['i512', 'global g: i512 = 0', 'i512 was removed'],
    ['[NxM]T', 'func f(p: *[2x3]u8) -> u8 => 1', 'packed arrays ([NxM]T) were removed: write nested arrays, [2][3]T'],
    ['[_]T', 'func f(p: *[_]u8) -> u8 => 1', '[_]T was removed: write the length, [3]T'],
    ['[?]T', 'func f(p: *[?]u8) -> u8 => 1', '[?]T was removed: store a sequence as a []T, its address and its length'],
    ['[#]T', 'func f(p: *[#]u8) -> u8 => 1', '[#]T was removed: store a sequence as a []T, its address and its length'],
    ['!*T', 'func f(p: !*u8) -> u8 => 1', '!*T was removed: address 0 is none, so a ?*T is one word, 0 for none: write ?*T'],
    ['![*]T', 'func f(p: ![*]u8) -> u8 => 1', '!*T was removed'],
    ['+|', 'func f(a: u8) -> u8 => a +| 1', 'saturating operators (+| -| *|) were removed: compute in a wider type'],
    ['*|=', 'func f(a: u8) {\n  let b = a\n  b *|= 2\n}', 'saturating operators (+| -| *|) were removed'],
    ['b"…"', 'data d = b"SGk="', 'base64 strings (b"…") were removed: write the bytes as a hex string, x"…"'],
    ['0o', 'def o = 0o17', 'octal literals (0o) were removed'],
    ['\\u{…}', 'data d = "\\u{41}"', '\\u{...} escapes were removed: write the UTF-8 bytes, \\xHH each'],
    ["\\u{…} in single quotes", "def c = '\\u{df}'", "\\u{...} escapes were removed: write the character itself"],
    ["\\u{…} in a string with an apostrophe", 'data d = "it\'s \\u{e9}"', '\\u{...} escapes were removed: write the UTF-8 bytes'],
    ['a malformed number that is no array size', 'func f() -> u32 => 2x3', '2x3 is no number: a number is digits'],
    ['a template', 'func f(a: []u8) -> [][]u8 => &`a${a}`', 'template literals were removed: write the pieces as a list, &["Hi ", name, "!"]'],
    ['int(N)', 'func f(a: int(5)) -> u8 => 1', 'int(N) was removed: the type of a constant is not written'],
    ['float(N)', 'global g: float(1.5) = 1.5', 'float(N) was removed'],
    ['a test without a name', 'test { assert true }', 'a test needs a name: test "what it checks" { ... }'],
    ['=> after if', 'func f(c: bool) -> u32 => if c => 1 else => 2', 'the body of an if, elif, else or loop is a block'],
    ['=> after loop', 'func f() {\n  loop => break\n}', 'the body of an if, elif, else or loop is a block'],
    ['=> after a condition with blocks in it', 'func f(x: bool) -> u32 => if (if x { true } else { false }) => 1 else { 2 }', 'the body of an if, elif, else or loop is a block'],
    ['=> after a condition that is an if', 'func f(x: bool) -> u32 => if if x { true } else { false } => 1 else { 2 }', 'the body of an if, elif, else or loop is a block'],
    ['=> on the line after a condition', 'func f(ready: bool) {\n  while ready\n  => break\n}', 'the body of an if, elif, else or loop is a block'],
    ['=> after else', 'func f(c: bool) -> u32 => if c { 1 } else => 2', 'the body of an if, elif, else or loop is a block'],
    ['def x: T = v', 'def x: u32 = 5', "a def's type is written on its value: def x = 5:u32"],
    ['memory N M', 'memory 1 2', 'memory takes one size, its pages at the start: memory 1'],
    ['memory N M in hexadecimal', 'memory 0x1 0x2', 'memory takes one size, its pages at the start: memory 1'],
    ['memory N M in binary', 'export memory 0b1 2', 'memory takes one size, its pages at the start: memory 1'],
    ['sizeof data', 'func f() -> u32 => sizeof data', 'sizeof data was removed'],
    ['set', 'func f(a: u32) -> u32 {\n  let b = a\n  set b = 2\n  return b\n}', 'set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v'],
    ['set of several names', 'func f() {\n  let (a, b) = (1, 2)\n  set a, b = (b, a)\n}', 'set was removed'],
    ['match', 'func f(a: u32) -> u32 => match a { 1 => 2, _ => 3 }', 'match was removed: write if, elif and else, and take an enum apart with if let and elif let'],
    ['a match statement', 'func f(a: u32) {\n  match a {\n    _ => {}\n  }\n}', 'match was removed'],
    ['let a, b', 'func f() {\n  let a, b = (1, 2)\n}', 'a let takes several names in parentheses: let (a, b) = v'],
    ['a global without a type or a value', 'global g\n)', 'a global needs a type or a value'],
  ]
  for (const [name, source, message] of cases) {
    test(name, () => {
      expect(said(source)).toContain(message)
    })
  }

  test('a type that does not parse is no missing value', () => {
    for (const source of ['func f() {\n  let x: )\n}', 'global g:', 'global (a, b', 'func f() {\n  let x: u32\n  )\n}', 'global g: *u8\n)']) {
      expect([source, said(source)]).toEqual([source, expect.not.stringContaining('needs a type or a value')])
    }
  })

  test('a ( after a block comment that holds a line break starts a statement', () => {
    const source = 'func g(x: u32) -> u32 => x\nfunc f() -> u32 {\n  let (a, b) = (1:u32, 2:u32)\n  let c = g(a) /* a\n  b */ (a, b) = (b, a)\n  let d = g /* one line */ (b)\n  return a + c + d\n}\n'
    expect(parse(source).errors).toEqual([])
  })
})

// What a syntax error says where the source writes what another language
// would (let mut, a capitalised or reserved name, *p, a function without a
// body, let &a): what Encantis writes, at the place it is about.
describe('mistakes from other languages', () => {
  const at = (source: string) => {
    const error = parse(source).errors[0]
    return { said: error?.shortMessage, where: error?.message.split('\n')[0] }
  }
  const upper = (name: string, thing: string, lower: string) =>
    `'${name}' starts with an upper-case letter, so it names a type; a ${thing}'s name starts with a lower-case letter: write '${lower}'`
  const place = (base: string, rest: string) => `a place being assigned starts with a name: where ${base} gives a pointer, bind it first, 'let v = ${base}', then 'v${rest}'`
  const reached = (base: string, rest: string) => `a place being assigned starts with a name: bind what it is reached through first, 'let v = ${base}', then 'v${rest}'`
  const value = (text: string) => `'${text}' is a value, not a place: a place is a variable, or a field, element or .* reached from one`
  test('a continuation of an expression is no assignment statement', () => {
    for (const prefix of ['take(', 'take(1,', 'take(x +', 'let n =', 'let n = xs[']) {
      const error = parse(`func f() {\n  ${prefix}\n    g(a).y = 1\n  )\n}`).errors[0]
      expect(error.shortMessage).not.toContain('a place being assigned')
    }
  })
  const cases: [string, string, string, string][] = [
    ['a call as a place', 'func f() { land(t).boats -= 1 }', place('land(t)', '.boats -= 1'), 'Line 1, col 12:'],
    ['a field of a returned value', 'type Land = (y: u32)\nfunc land(t: u32) -> Land => Land(t)\nfunc f() { land(1).y -= 1 }', place('land(1)', '.y -= 1'), 'Line 3, col 12:'],
    ['a computed pointer', 'func f() { (q + 3)[..n] = 0 }', place('q + 3', '[..n] = 0'), 'Line 1, col 12:'],
    ['what a call points to', 'func f() { f().* = 1 }', reached('f()', '.* = 1'), 'Line 1, col 12:'],
    ['a view (#616)', 'func clear(w: u32, n: u32) { view(F, w as [*]mut u8)[..n] = 0 }', reached('view(F, w as [*]mut u8)', '[..n] = 0'), 'Line 1, col 30:'],
    ['a cast of an address (#616)', 'func f() { ((&f.x) as [*]mut i32)[i] += 1 }', reached('(&f.x) as [*]mut i32', '[i] += 1'), 'Line 1, col 12:'],
    ['a number (#595)', 'func f() { 5 = x }', value('5'), 'Line 1, col 12:'],
    ['a call (#595)', 'func f() { f() = 1 }', value('f()'), 'Line 1, col 12:'],
    ['fields in a pattern (#595, #616)', 'func f() { (a.owner, b.owner) = (b.owner, a.owner) }', "a pattern assigns variables only, not fields or elements: write 'let (a_owner, b_owner) = (b.owner, a.owner)', then 'a.owner = a_owner' and 'b.owner = b_owner'", 'Line 1, col 12:'],
    ['fields and a variable in a pattern', 'func f() {\n  (p.x, b, xs[i]) = (b, p.x, 0)\n}', "a pattern assigns variables only, not fields or elements: write 'let (p_x, b2) = (b, p.x)', then 'p.x = p_x', 'b = b2' and 'xs[i] = 0'", 'Line 2, col 3:'],
    ['a keyword as an argument name (#600)', 'func f(x: u32) -> u32 => copy(to: x)', "'to' is a keyword: choose another name", 'Line 1, col 31:'],
    ['a keyword as an import name (#600)', 'import "env" (func to(x: u32))', "'to' is a keyword: choose another name", 'Line 1, col 20:'],
    ['an import of a group without its name', 'import "env" (\n  "a" func a()\n  func now() -> f64\n)', "an import names what it imports: write '\"now\" func now(…)'", 'Line 3, col 3:'],
    ['a second conversion (#600)', 'func f(x: u32) -> f32 => x asbits u32 asbits f32', 'a value takes one conversion: write the first in parentheses, (x asbits u32) asbits f32', 'Line 1, col 39:'],
    ['a conversion after an annotation', 'func f() -> u32 => 5.0e9:f64 to u32', 'a value takes one conversion: write the first in parentheses, (5.0e9:f64) to u32', 'Line 1, col 30:'],
    ['an annotation after a conversion (#663)', 'func f(x: u16) -> u32 => x as u8:u32', 'a value takes one conversion: write the first in parentheses, (x as u8):u32', 'Line 1, col 33:'],
    ['an annotation after an annotation (#663)', 'func f(x: u16) -> u32 => x:u16:u32', 'a value takes one conversion: write the first in parentheses, ((x):u16):u32', 'Line 1, col 31:'],
    ['an annotation that does not widen (#663)', 'func f(x: u16) -> u8 => x:u16:u8', 'a value takes one conversion: write the first in parentheses', 'Line 1, col 30:'],
    ['a conversion and an annotation after one (#663)', 'func f(x: u16) -> u32 => x as u8 as u16:u32', 'a value takes one conversion: write the first in parentheses, ((x as u8) as u16):u32', 'Line 1, col 34:'],
    ['an annotation a literal is no value of', 'func f() -> u32 => 256:u8:u32', 'a value takes one conversion: write the first in parentheses', 'Line 1, col 26:'],
    ['a conversion of an element', 'func f(p: *P) -> u8 => p.xs[2] to u32 as u8', 'a value takes one conversion: write the first in parentheses, (p.xs[2] to u32) as u8', 'Line 1, col 39:'],
    ['a pointer type on a line of its own (#560)', 'func f() {}\nglobal x:\n  *i128 = 1', 'i128 was removed: the wide integers are unsigned, u128, u256 and u512', 'Line 3, col 4:'],
    ['*p after a ( in a string (#560)', 'func f(p: *u32) -> u32 => g("(", *p)', "'*p' is no dereference: write 'p.*'", 'Line 1, col 34:'],
    ['*q = v after a p.*', 'func f(p: *u32, q: *mut u32) {\n  let x = p.*\n  *q = x\n}', "'*q' is no dereference: write 'q.*'", 'Line 3, col 3:'],
    ['a conversion of a value too long to repeat', `func f(x: u32) -> u32 => min(x, ${'1 + '.repeat(30)}1) as u8 as u32`, 'a value takes one conversion: write the first in parentheses', 'Line 1, col 162:'],
    ['compound assignment to a pattern', 'func f() { (a, b) += (1, 2) }', "a tuple pattern takes only '=': apply '+=' to each variable separately", 'Line 1, col 12:'],
    ['compound assignment to a pattern of places (#595)', 'func f() { (a.x, b) += (1, 2) }', "a tuple pattern takes only '=', and assigns variables only: apply '+=' to each place separately: 'a.x += 1' and 'b += 2'", 'Line 1, col 12:'],
    ['compound assignment to a name in parentheses (#595)', 'func f() { (b) += 1 }', "a name in parentheses is a pattern, which takes only '=': write 'b += 1'", 'Line 1, col 12:'],
    ['a fill through a cast', 'func zero(p: u32, n: u32) {\n  (p as [*]mut u8)[..n] = 0\n}', reached('p as [*]mut u8', '[..n] = 0'), 'Line 2, col 3:'],
    ['a fill through a const cast', 'func zero(p: u32, n: u32) {\n  (p as [*]u8)[..n] = 0\n}', reached('p as [*]mut u8', '[..n] = 0'), 'Line 2, col 3:'],
    ['let mut', 'func f() -> u32 {\n  let mut x = 0\n  return x\n}', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 2, col 7:'],
    ['let mut with a type', 'func f() {\n  let mut n: u32 = 0\n}', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 2, col 7:'],
    ['a capitalised let', 'func f() -> u32 {\n  let N = 5\n  return N\n}', upper('N', 'variable', 'n'), 'Line 2, col 7:'],
    ['a capitalised global', 'global MAX_LEN: u32 = 5', upper('MAX_LEN', 'variable', 'max_len'), 'Line 1, col 8:'],
    ['a capitalised part of a pattern', 'func f() {\n  let (a, Rest) = (1, 2)\n}', upper('Rest', 'variable', 'rest'), 'Line 2, col 11:'],
    ['a capitalised parameter', 'func f(a: u32, BufLen: u32) -> u32 => a', upper('BufLen', 'parameter', 'buf_len'), 'Line 1, col 16:'],
    ['a capitalised field', 'type P = (X: u32, y: u32)', upper('X', 'field', 'x'), 'Line 1, col 11:'],
    ['a keyword as a variable', 'func f() -> u32 {\n  let data = 5\n  return data\n}', "'data' is a keyword: choose another name", 'Line 2, col 7:'],
    ['a keyword as a loop variable', 'func f(xs: []u8) {\n  for i, data in xs {}\n}', "'data' is a keyword: choose another name", 'Line 2, col 10:'],
    ['a keyword as a parameter', 'func f(n: u32, data: []u8) -> u32 => n', "'data' is a keyword: choose another name", 'Line 1, col 16:'],
    ['a keyword as a function', 'func set(x: u32) -> u32 => x', "'set' is a keyword: choose another name", 'Line 1, col 6:'],
    ['*p = v', 'func f(p: *mut u32, v: u32) {\n  *p = v\n}', "'*p' is no dereference: write 'p.*'", 'Line 2, col 3:'],
    ['x = *p', 'func f(p: *u32) -> u32 {\n  let x = *p\n  return x\n}', "'*p' is no dereference: write 'p.*'", 'Line 2, col 11:'],
    ['*p in an argument', 'func g(x: u32) -> u32 => x\nfunc f(p: *u32) -> u32 => g(*p)', "'*p' is no dereference: write 'p.*'", 'Line 2, col 29:'],
    ['**pp of a field', 'func f(q: *Q) -> u32 => 1 + **q.next', "'**q.next' is no dereference: write 'q.next.*.*'", 'Line 1, col 29:'],
    ['a function without a body', 'func sqrt(x: f64) -> f64\nfunc f(x: f64) -> f64 => sqrt(x)', "a function needs a body: '{ ... }' or '=> expr'; 'sqrt' is a builtin, so no declaration is needed", 'Line 1, col 25:'],
    ['a function without a body at the end', 'func f() -> u32 => 1\nfunc area(w: u32, h: u32) -> u32\n', "a function needs a body: '{ ... }' or '=> expr'", 'Line 2, col 33:'],
    ['a nested function without a body', 'func f() -> u32 {\n  func g(x: u32)\n  return 1\n}', "a function needs a body: '{ ... }' or '=> expr'", 'Line 2, col 17:'],
    ['if let &a', 'func f(buf: []mut u8, i: u32) {\n  if let &a = &buf[i] {\n    a.* = 0\n  }\n}', "a binding takes no &: remove the & before 'a', then 'a.*' reads or writes what it points to", 'Line 2, col 10:'],
    // Found in review (#552): each rewrite must itself be right
    ['if let &v of an element, no address', 'func f(xs: []u8, i: u32) {\n  if let &v = xs[i] { }\n}', "a binding takes no &: remove the & before 'v'", 'Line 2, col 10:'],
    ['let &a with a comment after', 'func f(x: *u32) {\n  let &a = x // the first\n}', "a binding takes no &: remove the & before 'a'", 'Line 2, col 7:'],
    ['*ptrs[i]', 'func f(ptrs: []*u32, i: u32) -> u32 => 1 + *ptrs[i]', "'*ptrs[i]' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not known to be in range is taken with if let first", 'Line 1, col 44:'],
    ['*get(), a call: no rewrite', 'func f() -> u32 => *get().next', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 20:'],
    ['*get(")"): no rewrite', 'func f() -> u32 => *get(")")', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 20:'],
    ['*ps [0]: no rewrite', 'func f(ps: []*u32) -> u32 => *ps [0]', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 30:'],
    ['**p = v after a call', 'func f(p: **u32) {\n  g()\n  **p = 5\n}', "'**p' is no dereference: write 'p.*.*'", 'Line 3, col 3:'],
    ['*x.y[0] in an argument', 'func f(x: u32) {\n  let y = g(*x.y[0])\n}', "'*x.y[0]' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not known to be in range is taken with if let first", 'Line 2, col 13:'],
    // (#560)
    ['*ps with an index on the next line', 'func f(ps: *[1]*u32) -> u32 => *ps // the first\n  [0]', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 32:'],
    ['*p with a field on the next line', 'func f(p: *P) -> u32 => *p\n  .next', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 25:'],
    ['*p with a pattern on the next line', 'func f(p: *u32) {\n  let x = *p\n  (a, b) = (1, 2)\n}', "'*p' is no dereference: write 'p.*'", 'Line 2, col 11:'],
    ['a let named mut', 'func f() { let mut = 1 }', "'mut' is a keyword: choose another name", 'Line 1, col 16:'],
    ['a let named mut with a type', 'func f() { let mut: u32 = 1 }', "'mut' is a keyword: choose another name", 'Line 1, col 16:'],
    ['a loop variable named mut before a (', 'func f() { for mut in(3) {} }', "'mut' is a keyword: choose another name", 'Line 1, col 16:'],
    ['a field, whose struct may be in registers', 'func f(v: (x: u32)) {\n  let &a = &v.x\n}', "a binding takes no &: remove the & before 'a'", 'Line 2, col 7:'],
    ['a loop variable named mut', 'func f(xs: []u8) { for mut in xs {} }', "'mut' is a keyword: choose another name", 'Line 1, col 24:'],
    ['a second loop variable named mut', 'func f(xs: []u8) { for i, mut in xs {} }', "'mut' is a keyword: choose another name", 'Line 1, col 27:'],
    ['if let & of a keyword', 'func f(buf: []mut u8, i: u32) { if let &data = &buf[i] { } }', "a binding takes no &, and 'data' is a keyword: remove the &, and choose another name", 'Line 1, col 40:'],
    ['let & of a keyword', 'func f(p: *u8) {\n  let &data = p\n}', "a binding takes no &, and 'data' is a keyword: remove the &, and choose another name", 'Line 2, col 7:'],
    ['if let &_', 'func f(buf: []mut u8, i: u32) { if let &_ = &buf[i] { } }', "a binding takes no &: remove the & before '_'", 'Line 1, col 40:'],
    ['let & of a name that is none', 'func f(p: *u8) {\n  let &_p = p\n}', "a binding takes no &: remove the & before '_p'", 'Line 2, col 7:'],
    ['let & of an element', 'func f(ps: []*u8, i: u32) {\n  let &a = ps[i]\n}', "a binding takes no &: remove the & before 'a'", 'Line 2, col 7:'],
    ['let & of the address of a variable', 'func f(x: u8) {\n  let &a = &x\n}', "a binding takes no &: remove the & before 'a'", 'Line 2, col 7:'],
    ['mut before a loop variable', 'func f() {\n  for mut i in 10 { i += 1 }\n}', "a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it", 'Line 2, col 7:'],
    ['mut before a second loop variable', 'func f(xs: []u8) {\n  for i, mut x in xs { }\n}', "a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it", 'Line 2, col 10:'],
    ['let &p, no .* advice outside if let', 'func f(s: []mut u8, i: u32) {\n  let &p = &s[i]\n}', "a binding takes no &: remove the & before 'p'", 'Line 2, col 7:'],
    ['let &a before a }: no rewrite', 'func f(x: *u32) { let &a = x }', "a binding takes no &: remove the & before 'a'", 'Line 1, col 23:'],
    ['let mut before a }', 'func f() { let mut x: u32 }', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 1, col 16:'],
    ['a C prototype', 'func sqrt(x: f64) -> f64;\nfunc g() {}', "a function needs a body: '{ ... }' or '=> expr'; 'sqrt' is a builtin, so no declaration is needed", 'Line 1, col 25:'],
    ['*p.*, a suffix not read', 'func f(p: **u32) -> u32 => *p.*', "a * before a value is no dereference: write '.*' after the pointer", 'Line 1, col 28:'],
    ['*p = v after a statement', 'func f(p: *mut u32) {\n  let y = 1\n  *p = 5\n}', "'*p' is no dereference: write 'p.*'", 'Line 3, col 3:'],
    ['*p += 1 after a call', 'func f(p: *mut u32) {\n  g()\n  *p += 1\n}', "'*p' is no dereference: write 'p.*'", 'Line 3, col 3:'],
    ['*p = v after an if', 'func f(p: *mut u32) {\n  if true { }\n  *ptrs[1] -= 1\n}', "'*ptrs[1]' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not known to be in range is taken with if let first", 'Line 3, col 3:'],
    ['*p in an argument on the next line', 'func f(x: u32) {\n  g(x,\n    *p)\n}', "'*p' is no dereference: write 'p.*'", 'Line 3, col 5:'],
    ['a ** b', 'func f(a: u32, b: u32) -> u32 => a ** b', 'there is no ** operator', 'Line 1, col 36:'],
    ['a capitalised name whose lower case is a keyword', 'func f() {\n  let Data = 5\n}', "'Data' starts with an upper-case letter, so it names a type; a variable's name starts with a lower-case letter", 'Line 2, col 7:'],
    ['a capitalised loop variable', 'func f(xs: []u8) {\n  for X in xs {}\n}', upper('X', 'variable', 'x'), 'Line 2, col 7:'],
    ['a capitalised second loop variable', 'func f(xs: []u8) {\n  for i, X in xs {}\n}', upper('X', 'variable', 'x'), 'Line 2, col 10:'],
    ['a capitalised parameter of a capitalised type', 'func g(N: Foo) {}', upper('N', 'parameter', 'n'), 'Line 1, col 8:'],
    ['a capitalised field of a variant', 'enum Shape { Circle(R: f32), Square }', upper('R', 'field', 'r'), 'Line 1, col 21:'],
    ['let mut with a type and no value', 'func f() {\n  let mut x: u32\n  let y = 1\n}', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 2, col 7:'],
    ['let mut with a comment', 'func f() {\n  let mut x: u32 // counter\n  x = 1\n}', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 2, col 7:'],
    ['let mut of a pattern', 'func f() {\n  let mut (a, b) = g()\n}', "there is no 'let mut': every let can be assigned; remove 'mut'", 'Line 2, col 7:'],
    ['mut in a pattern', 'func f() {\n  let (mut a, b) = g()\n}', "there is no 'mut' before a name: every variable can be assigned; remove 'mut'", 'Line 2, col 8:'],
    ['mut before a parameter', 'func f(x: u32, mut y: u32) {}', "there is no 'mut' before a name: every parameter can be assigned; remove 'mut'", 'Line 1, col 16:'],
    ['a function without a body before a comment', 'func f() -> u32 // result.\nfunc g() {}', "a function needs a body: '{ ... }' or '=> expr'", 'Line 1, col 16:'],
    ['a function without a body before a block comment', 'func f(x: u32) -> u32 /* a = b { */\nfunc g() {}', "a function needs a body: '{ ... }' or '=> expr'", 'Line 1, col 22:'],
    ['a function of one unnamed parameter without a body', 'func f() -> u32 => 1\nfunc ignore i32 -> i32\nfunc g() {}', "a function needs a body: '{ ... }' or '=> expr'", 'Line 2, col 23:'],
    ['an exported builtin name without a body', 'export "sqrt" func sqrt(x: f64) -> f64\nfunc g() {}', "a function needs a body: '{ ... }' or '=> expr'", 'Line 1, col 39:'],
    ['a generic type without a body', 'func Vec(comptime T: type) -> type\nfunc g() {}', "a generic type needs a body: '=> T', the type it is", 'Line 1, col 35:'],
  ]
  for (const [name, source, message, where] of cases) {
    test(name, () => {
      expect(at(source)).toEqual({ said: message, where })
      expect(parse(source).errors[0]?.message).not.toContain('Expected')
    })
  }

  test('a declared type takes no conversion', () => {
    for (const source of ['func f() {\n  let x: u32 as u8\n}', 'func f(x: u32 as u8) {}', 'func f(comptime n: u32 as u8) {}', 'global x: u32 as u8', 'type T = (a: u8, x: u32 as u8)', 'func f() {\n  let x: u16:u32 = 5\n}', 'func f(x: u16:u32) {}', 'func f(p: (x: u16:u32)) {}', 'func f() -> u16:u32 => 5', 'global x: u16:u32 = 5', 'func f(x: u16) { if x as u8: { } }']) {
      expect(parse(source).errors).toHaveLength(1)
      expect(at(source).said).not.toContain('one conversion')
    }
  })

  test('what is right stays right', () => {
    const source = `type Q = (next: *u32)
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func scale(comptime n: u32, p: *[n]u32) -> u32 => p[0] * n
func f(p: *mut u32, q: *Q, xs: []u32, data_len: u32) -> u32 {
  let format = data_len
  p.* = q.next.* * 2
  let size = sizeof(*u32)
  if let x = &xs[0] { x.* }
  return larger(u32, format, size) + p.*
}
`
    expect(parse(source).errors).toEqual([])
  })

  test('other errors keep their own message', () => {
    expect(at('func f() {\n  set a = 1\n}').said).toContain('set was removed')
    expect(at('func f() -> u32 => func g() -> u32 => 1').said).toContain('a function is not a value')
    expect(parse('func f(T: Ord) {}').errors[0]?.message).toContain('Expected')
    // A pointer type where only a type can be: not a dereference
    expect(at('func f(*i128) {}').said).toContain('i128 was removed')
    expect(at('func f() -> u32 => sizeof(*i128)').said).toContain('i128 was removed')
    expect(at('func f() {\n  let t: (u32, *p) = 0\n}').said).not.toContain('dereference')
    expect(at('func f(x: u32) {\n  let y = g(*mut x)\n}').said).not.toContain('dereference')
    expect(at('enum Shape { Circle(*point) }').said).not.toContain('dereference')
    expect(at('type Q = [](u32, *point)').said).not.toContain('dereference')
    // A line that starts with * after a statement, read as a multiplication
    expect(parse('func f(a: u32, b: u32) -> u32 {\n  let y = a\n    * b\n  return y\n}').errors).toEqual([])
    expect(parse('import "env" (\n  "log" func log(x: u32)\n  oops\n)').errors[0]?.message).toContain('Expected')
  })
})
