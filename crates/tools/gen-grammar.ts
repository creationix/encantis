// Writes crates/encantis-compiler/src/parser/grammar.rs from
// packages/compiler/encantis-grammar.ohm: the grammar as Ohm reads it (rule
// bodies, descriptions, the built-in rules it inherits), as Rust data for the
// matchers in parser/ohm.rs and parser/fast.rs.
//
//   bun crates/tools/gen-grammar.ts
//
// Rules with parameters (ListOf<Param, ",">) are written out once for each
// way they are applied, under the name Ohm memoizes them by, so the Rust
// matcher has no parameters to substitute.

import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import * as ohm from 'ohm-js'
import { semanticsActions } from '../../packages/compiler/encantis-actions'

const root = join(import.meta.dir, '../..')
const g: any = ohm.grammar(readFileSync(join(root, 'packages/compiler/encantis-grammar.ohm'), 'utf8'))
const pexprs = (ohm as any).pexprs

type Out = { key: string; name: string; description: string | null; body: any; args: any[] }
const rules = new Map<string, Out>()
const order: string[] = []

const kind = (e: any): string => e.constructor.name

function need(app: any): string {
  const key: string = app.toMemoKey()
  if (rules.has(key)) return key
  const info = g.rules[app.ruleName]
  if (!info) throw new Error(`no rule ${app.ruleName}`)
  const out: Out = { key, name: app.ruleName, description: info.description ?? null, body: info.body, args: app.args }
  rules.set(key, out)
  order.push(key)
  return key
}

// The Rust name of a rule: its own, or for a rule applied with arguments
// (NonemptyListOf<Field,",">) the name with the arguments spelt out
const PUNCT: Record<string, string> = { ',': 'comma', '.': 'dot', ';': 'semi', ':': 'colon', '|': 'bar' }
const KEYWORDS = new Set(
  'as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen'.split(
    ' ',
  ),
)
function ident(key: string): string {
  const open = key.indexOf('<')
  if (open < 0) return KEYWORDS.has(key) ? `r#${key}` : key
  const args = key.slice(open + 1, -1)
  const parts = args.match(/"(?:[^"\\]|\\.)*"|[A-Za-z_]\w*/g) ?? []
  return [key.slice(0, open), ...parts.map((p) => (p.startsWith('"') ? (PUNCT[JSON.parse(p)] ?? JSON.parse(p)) : p))].join('_')
}

const rustStr = (s: string) => {
  let out = '"'
  for (const c of s) {
    const n = c.codePointAt(0) as number
    if (c === '"' || c === '\\') out += `\\${c}`
    else if (n < 0x20 || n > 0x7e) out += `\\u{${n.toString(16)}}`
    else out += c
  }
  return `${out}"`
}

// The Rust expression for e, an expression of a rule applied with `args`
function emit(e: any, args: any[]): string {
  if (e === pexprs.any) return 'Any'
  if (e === pexprs.end) return 'End'
  switch (kind(e)) {
    case 'Alt':
      return `Alt(&[${e.terms.map((t: any) => emit(t, args)).join(', ')}])`
    case 'Seq':
      return `Seq(&[${e.factors.map((t: any) => emit(t, args)).join(', ')}])`
    case 'Star':
      return `Iter(&${emit(e.expr, args)}, 0, usize::MAX, ${e.getArity()}, '*')`
    case 'Plus':
      return `Iter(&${emit(e.expr, args)}, 1, usize::MAX, ${e.getArity()}, '+')`
    case 'Opt':
      return `Iter(&${emit(e.expr, args)}, 0, 1, ${e.getArity()}, '?')`
    case 'Not':
      return `Not(&${emit(e.expr, args)})`
    case 'Lookahead':
      return `Lookahead(&${emit(e.expr, args)})`
    case 'Lex':
      return `Lex(&${emit(e.expr, args)})`
    case 'Apply':
      return `Apply(Rule::${ident(need(e.substituteParams(args)))})`
    case 'Param':
      return emit(args[e.index], [])
    case 'Terminal':
      return `Terminal(${rustStr(e.obj)})`
    case 'Range':
      if (e.matchCodePoint) throw new Error('a range of code points')
      return `Range(${rustStr(e.from)}, ${rustStr(e.to)})`
    case 'UnicodeChar':
      return `UnicodeChar(${rustStr(e.categoryOrProp)})`
    case 'CaseInsensitiveTerminal': {
      const terminal = args[e.obj.index]
      if (kind(terminal) !== 'Terminal') throw new Error('expected a Terminal expression')
      return `CaseInsensitive(${rustStr(terminal.obj)})`
    }
    default:
      throw new Error(`unsupported ${kind(e)}`)
  }
}

// Every rule can be a start rule, the inherited ones too; `spaces` is what
// the matcher skips.
const names: string[] = []
for (const name in g.rules) names.push(name)
for (const name of names) if (g.rules[name].formals.length === 0) need(new pexprs.Apply(name))

const bodies: string[] = []
for (let i = 0; i < order.length; i++) {
  const r = rules.get(order[i]) as Out
  const description = r.description === null ? 'None' : `Some(${rustStr(r.description)})`
  bodies.push(
    `    // ${r.key}\n    RuleInfo { key: ${rustStr(r.key)}, name: ${rustStr(r.name)}, description: ${description}, action: ${r.args.length === 0 && r.name in semanticsActions}, arity: ${r.body.getArity()}, body: ${emit(r.body, r.args)} },`,
  )
}

const out = `//! The grammar of Encantis, as data for the matcher (\`ohm.rs\`).
//!
//! GENERATED by \`bun crates/tools/gen-grammar.ts\` from
//! \`packages/compiler/encantis-grammar.ohm\`, which holds the comments; do not
//! edit by hand while that file is the source of truth. One entry for each
//! rule, in the names of the grammar: an alternative with a case name
//! (\`-- group\`) is a rule of its own (\`ImportDecl_group\`), and a rule with
//! parameters is written out for each way it is applied
//! (\`NonemptyListOf<Field,",">\` is \`NonemptyListOf_Field_comma\`). The
//! built-in rules Ohm gives every grammar come last.

#![allow(non_camel_case_types)]

use super::ohm::PExpr::{self, *};
use super::ohm::RuleInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Rule {
${order.map((k) => `    ${ident(k)},`).join('\n')}
}

/// What skips whitespace and comments before a token of a syntactic rule.
pub static APPLY_SPACES: PExpr = Apply(Rule::spaces);

pub static RULES: [RuleInfo; ${order.length}] = [
${bodies.join('\n')}
];

/// What a match from each rule evaluates: the rule, then the end of the input.
pub static START: [PExpr; ${order.length}] = [
${order.map((k) => `    Seq(&[Apply(Rule::${ident(k)}), End]),`).join('\n')}
];

impl Rule {
    pub fn info(self) -> &'static RuleInfo {
        &RULES[self as usize]
    }

    /// The rule of a name, as a start rule is given: one without parameters.
    pub fn named(name: &str) -> Option<Rule> {
        Some(match name {
${order
  .filter((k) => !k.includes('<'))
  .map((k) => `            ${rustStr(k)} => Rule::${ident(k)},`)
  .join('\n')}
            _ => return None,
        })
    }
}
`
writeFileSync(join(root, 'crates/encantis-compiler/src/parser/grammar.rs'), out)
console.log(`${order.length} rules`)
