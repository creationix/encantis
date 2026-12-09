// Type parsing and stringifying library
// Parses type strings using the Encantis grammar and converts to/from ResolvedType

import { grammar, semantics } from './encantis-grammar'
import type * as AST from './ast'
import { ungroupedType } from './ast'
import {
  type ResolvedType,
  type ArraySize,
  primitive,
  pointer,
  array,
  slice,
  manyPointer,
  tuple,
  field,
} from './types'

// Parse a type string to AST.Type
export function parseTypeAST(s: string): AST.Type {
  const match = grammar.match(s, 'Type')
  if (match.failed()) {
    throw new Error(`Failed to parse type: ${s}\n${match.message}`)
  }
  return semantics(match).toAST() as AST.Type
}

// Convert AST.Type to ResolvedType
export function astToResolved(ast: AST.Type): ResolvedType {
  switch (ast.kind) {
    case 'OptionalType':
      throw new Error(`?${ast.type.kind === 'TypeRef' ? ast.type.name : 'T'} names a type, which cannot be resolved without context`)

    case 'PrimitiveType':
      // A bound written as a name or an expression needs the checker.
      if (ast.bound) throw new Error(`a range bound written as an expression cannot be resolved without context`)
      return primitive(ast.name)

    case 'PointerType':
      return pointer(astToResolved(ast.pointee), ast.mutable, ast.optional, ast.nullable)

    case 'IndexedType': {
      const element = astToResolved(ast.element)

      // Many-pointer [*]T - pointer to unbounded array
      if (ast.manyPointer) {
        const many = manyPointer(element, ast.mutable)
        if (ast.optional) many.optional = true
        if (ast.nullable) many.nullable = true
        return many
      }

      // Slice []T - fat pointer (ptr + len)
      if (ast.size === null && ast.specifiers.length === 0) {
        return slice(element, ast.mutable, ast.optional)
      }

      // Build sizes array from size and specifiers
      const sizes: ArraySize[] = []

      // A length written as an expression needs the checker.
      if (ast.size === 'expr') throw new Error(`an array length written as an expression cannot be resolved without context`)
      if (ast.size !== null) sizes.push(ast.size)

      // Add framing specifiers (! for null-terminated, ? for LEB prefix)
      for (const spec of ast.specifiers) {
        sizes.push(spec.kind === 'null' ? '!' : '?')
      }

      return array(element, sizes.length > 0 ? sizes : null)
    }

    case 'CompositeType':
      // (u32) is u32
      if (ungroupedType(ast) !== ast) return astToResolved(ungroupedType(ast))
      return tuple(
        ast.fields.map((f) => field(f.ident, astToResolved(f.type))),
      )

    case 'TypeRef':
      throw new Error(`TypeRef '${ast.name}' cannot be resolved without context`)

    case 'FuncType':
      throw new Error(`FuncType cannot be resolved in this context`)

    case 'TypeType':
    case 'BoundType':
    case 'TypeApply':
      throw new Error(`${ast.kind} cannot be resolved without context`)
  }
}

// Parse type string directly to ResolvedType
export function parseType(s: string): ResolvedType {
  const ast = parseTypeAST(s)
  return astToResolved(ast)
}
