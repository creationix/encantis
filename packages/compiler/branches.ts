// Where each break and continue goes: the do or loop it leaves or continues,
// found in the syntax alone, as the checker finds it (checkBranch). For the
// editor: the target of a branch, the branches of a target, and the places
// that name a label.

import type * as AST from './ast'

export type BranchTarget = AST.DoStmt | AST.LoopStmt | AST.WhileStmt | AST.ForStmt
export type BranchStmt = AST.BreakStmt | AST.ContinueStmt

export interface Branch {
  stmt: BranchStmt
  // null where it goes to none: an error the checker reports
  target: BranchTarget | null
}

const TARGET_KINDS: ReadonlySet<string> = new Set(['DoStmt', 'LoopStmt', 'WhileStmt', 'ForStmt'])
// What holds no statement
const NOT_CODE: ReadonlySet<string> = new Set(['span', 'type', 'signature', 'label'])

// Every break and continue of a module, in order, with the do or loop it
// goes to: a named one to the do or loop of that name around it, an unnamed
// break to the innermost do or loop, and an unnamed continue to the head of
// the innermost loop, past any do. A nested function's are its own.
export function branchesOf(module: AST.Module): Branch[] {
  const branches: Branch[] = []
  let open: BranchTarget[] = []
  const walk = (node: unknown): void => {
    if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return
    if (Array.isArray(node)) {
      for (const n of node) walk(n)
      return
    }
    const kind = (node as { kind?: string }).kind
    if (kind === 'BreakStmt' || kind === 'ContinueStmt') {
      const stmt = node as BranchStmt
      branches.push({ stmt, target: targetOf(stmt, open) })
    }
    const outer = open
    if (kind === 'FuncDecl') open = []
    if (kind && TARGET_KINDS.has(kind)) open = [...open, node as BranchTarget]
    for (const [key, child] of Object.entries(node)) if (!NOT_CODE.has(key)) walk(child)
    open = outer
  }
  walk(module.decls)
  return branches
}

function labelOf(target: BranchTarget): AST.Label | null {
  return target.kind === 'DoStmt' || target.kind === 'LoopStmt' ? target.label : null
}

function targetOf(stmt: BranchStmt, open: BranchTarget[]): BranchTarget | null {
  const name = stmt.label?.name
  for (let i = open.length - 1; i >= 0; i--) {
    const t = open[i]
    if (name ? labelOf(t)?.name === name : stmt.kind === 'BreakStmt' || t.kind !== 'DoStmt') return t
  }
  return null
}

// The length of the keyword a branch or a target starts with
function keywordLength(node: BranchStmt | BranchTarget): number {
  switch (node.kind) {
    case 'BreakStmt': return 5
    case 'ContinueStmt': return 8
    case 'DoStmt': return 2
    case 'LoopStmt': return 4
    case 'WhileStmt': return 5
    case 'ForStmt': return 3
  }
}

function within(offset: number, start: number, length: number): boolean {
  return offset >= start && offset <= start + length
}

export interface BranchGroup {
  target: BranchTarget
  branches: BranchStmt[]
  // The places to highlight: the target's keyword and name, its closing },
  // and each branch's keyword and name
  places: { offset: number; length: number }[]
}

// The do or loop whose keyword or name is at an offset, or the target of the
// break or continue there, with all the branches that go to it; null where
// none is
export function branchGroupAt(module: AST.Module, offset: number): BranchGroup | null {
  const branches = branchesOf(module)
  const at = (node: BranchStmt | BranchTarget) => {
    const label = node.kind === 'BreakStmt' || node.kind === 'ContinueStmt' ? node.label : labelOf(node)
    return within(offset, node.span.start, keywordLength(node)) || (!!label && within(offset, label.span.start, label.name.length))
  }
  let target = branches.find((b) => at(b.stmt))?.target ?? null
  if (!target) {
    const targets = new Set(branches.flatMap((b) => (b.target ? [b.target] : [])))
    target = [...targets].find(at) ?? targetAt(module, offset)
  }
  if (!target) return null
  const own = branches.filter((b) => b.target === target).map((b) => b.stmt)
  const places: BranchGroup['places'] = []
  const add = (node: BranchStmt | BranchTarget) => {
    places.push({ offset: node.span.start, length: keywordLength(node) })
    const label = node.kind === 'BreakStmt' || node.kind === 'ContinueStmt' ? node.label : labelOf(node)
    if (label) places.push({ offset: label.span.start, length: label.name.length })
  }
  add(target)
  places.push({ offset: target.body.span.end - 1, length: 1 })
  for (const b of own) add(b)
  return { target, branches: own, places }
}

// A do or loop with no branch to it whose keyword or name is at an offset
function targetAt(module: AST.Module, offset: number): BranchTarget | null {
  let found: BranchTarget | null = null
  const walk = (node: unknown): void => {
    if (found || !node || typeof node !== 'object' || ArrayBuffer.isView(node)) return
    if (Array.isArray(node)) {
      for (const n of node) walk(n)
      return
    }
    const kind = (node as { kind?: string }).kind
    if (kind && TARGET_KINDS.has(kind)) {
      const t = node as BranchTarget
      const label = labelOf(t)
      if (within(offset, t.span.start, keywordLength(t)) || (label && within(offset, label.span.start, label.name.length))) {
        found = t
        return
      }
    }
    for (const [key, child] of Object.entries(node)) if (!NOT_CODE.has(key)) walk(child)
  }
  walk(module.decls)
  return found
}

// How a target is shown: its keyword and name (do inland, loop again), a
// for's variables (for i, x), a while alone
export function targetText(target: BranchTarget, source: string): string {
  if (target.kind === 'ForStmt') return source.slice(target.span.start, target.binding.span.end)
  const label = labelOf(target)
  const keyword = source.slice(target.span.start, target.span.start + keywordLength(target))
  return label ? `${keyword} ${label.name}` : keyword
}

// What a break or continue whose keyword or name is at an offset does, for
// its hover: "leaves `do inland` (line 12)", "next pass of `for i` (line 8)"
export function branchHoverAt(module: AST.Module, source: string, offset: number): string | null {
  const branch = branchesOf(module).find((b) => {
    const s = b.stmt
    return within(offset, s.span.start, keywordLength(s)) || (!!s.label && within(offset, s.label.span.start, s.label.name.length))
  })
  if (!branch?.target) return null
  const line = source.slice(0, branch.target.span.start).split('\n').length
  const shown = `\`${targetText(branch.target, source)}\` (line ${line})`
  return branch.stmt.kind === 'BreakStmt' ? `leaves ${shown}` : `next pass of ${shown}`
}

// The label named at an offset, in a do or loop or a branch to one: where it
// is declared and every place that names it, in order
export function labelAt(module: AST.Module, offset: number): { name: string; declared: number; places: number[] } | null {
  const group = branchGroupAt(module, offset)
  const label = group && labelOf(group.target)
  if (!group || !label) return null
  const named = (l: AST.Label | null) => !!l && within(offset, l.span.start, l.name.length)
  if (!named(label) && !group.branches.some((b) => named(b.label))) return null
  const places = [label.span.start, ...group.branches.flatMap((b) => (b.label ? [b.label.span.start] : []))]
  return { name: label.name, declared: label.span.start, places: places.sort((a, b) => a - b) }
}

// The labels of the dos and loops around an offset, innermost first, that a
// break there (or a continue, loops only) can name: in its own function
export function labelsAround(module: AST.Module, offset: number, kind: 'break' | 'continue'): { name: string; target: BranchTarget }[] {
  let around: BranchTarget[] = []
  const walk = (node: unknown, open: BranchTarget[]): void => {
    if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return
    if (Array.isArray(node)) {
      for (const n of node) walk(n, open)
      return
    }
    const n = node as { kind?: string; span?: AST.Span }
    if (n.kind && n.span && (offset < n.span.start || offset > n.span.end)) return
    if (n.kind === 'FuncDecl') open = []
    if (n.kind && TARGET_KINDS.has(n.kind)) {
      const t = node as BranchTarget
      if (offset > t.body.span.start && offset < t.body.span.end) open = [...open, t]
    }
    if (n.kind === 'Block') around = open
    for (const [key, child] of Object.entries(node)) if (!NOT_CODE.has(key)) walk(child, open)
  }
  walk(module.decls, [])
  return around
    .filter((t) => kind === 'break' || t.kind !== 'DoStmt')
    .flatMap((t) => {
      const label = labelOf(t)
      return label ? [{ name: label.name, target: t }] : []
    })
    .reverse()
}
