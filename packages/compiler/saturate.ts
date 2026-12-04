// Saturating arithmetic (`+|`, `-|`, `*|`, reference 4.1): a helper function
// per operator and integer type of 64 bits or fewer, added to the module where
// it is called, as the wide integer helpers are. A result past the bounds of
// the type is the bound.

const NAMES: Record<string, string> = { '+|': 'add', '-|': 'sub', '*|': 'mul' }
const BITS: Record<string, number> = { u8: 8, u16: 16, u32: 32, u64: 64, i8: 8, i16: 16, i32: 32, i64: 64 }
const HELPER_REF = /\$__sat_(add|sub|mul)_([ui](?:8|16|32|64))\b/g

// The call of the helper for `op` on two operands of the integer type `name`.
export function saturatingCall(op: string, name: string, left: string, right: string): string {
  return `(call $__sat_${NAMES[op]}_${name} ${left} ${right})`
}

// The helpers the WAT calls.
export function saturatingHelpersFor(wat: string): string[] {
  const done = new Set<string>()
  for (const m of wat.matchAll(HELPER_REF)) done.add(`${m[1]} ${m[2]}`)
  return [...done].sort().map((key) => {
    const [op, name] = key.split(' ')
    return helper(op, name)
  })
}

function helper(op: string, name: string): string {
  const bits = BITS[name]
  const signed = name.startsWith('i')
  const head = `(func $__sat_${op}_${name} (param $a ${bits === 64 ? 'i64' : 'i32'}) (param $b ${bits === 64 ? 'i64' : 'i32'}) (result ${bits === 64 ? 'i64' : 'i32'})`
  return `  ${head}\n    ${bits === 64 ? body64(op, signed) : bodyNarrow(op, signed, bits)}\n  )`
}

// Up to 32 bits the exact result fits an i64: computed there, then clamped.
function bodyNarrow(op: string, signed: boolean, bits: number): string {
  if (!signed && op === 'sub') {
    return '(select (i32.const 0) (i32.sub (local.get $a) (local.get $b)) (i32.lt_u (local.get $a) (local.get $b)))'
  }
  const ext = signed ? 'i64.extend_i32_s' : 'i64.extend_i32_u'
  const max = signed ? 2n ** BigInt(bits - 1) - 1n : 2n ** BigInt(bits) - 1n
  const min = signed ? -(2n ** BigInt(bits - 1)) : 0n
  const lines = [
    '(local $r i64)',
    `(local.set $r (i64.${op} (${ext} (local.get $a)) (${ext} (local.get $b))))`,
    `(if (i64.gt_${signed ? 's' : 'u'} (local.get $r) (i64.const ${max})) (then (return (i32.const ${BigInt.asIntN(32, max)}))))`,
  ]
  if (signed) lines.push(`(if (i64.lt_s (local.get $r) (i64.const ${min})) (then (return (i32.const ${min}))))`)
  lines.push('(i32.wrap_i64 (local.get $r))')
  return lines.join('\n    ')
}

// At 64 bits the overflow is found from the wrapped result.
function body64(op: string, signed: boolean): string {
  const MAX = '(i64.const 0x7fffffffffffffff)'
  const MIN = '(i64.const 0x8000000000000000)'
  // The bound on the side of `sign`'s sign bit: MIN for a negative one.
  const bound = (sign: string) => `(i64.xor (i64.shr_s ${sign} (i64.const 63)) ${MAX})`
  const a = '(local.get $a)'
  const b = '(local.get $b)'
  const r = '(local.get $r)'
  if (!signed) {
    if (op === 'add') return `(local $r i64)\n    (local.set $r (i64.add ${a} ${b}))\n    (select (i64.const -1) ${r} (i64.lt_u ${r} ${a}))`
    if (op === 'sub') return `(select (i64.const 0) (i64.sub ${a} ${b}) (i64.lt_u ${a} ${b}))`
    return `(if (i64.ne ${b} (i64.const 0)) (then (if (i64.gt_u ${a} (i64.div_u (i64.const -1) ${b})) (then (return (i64.const -1))))))\n    (i64.mul ${a} ${b})`
  }
  if (op === 'add') return `(local $r i64)\n    (local.set $r (i64.add ${a} ${b}))\n    (if (i64.lt_s (i64.and (i64.xor ${a} ${r}) (i64.xor ${b} ${r})) (i64.const 0)) (then (return ${bound(a)})))\n    ${r}`
  if (op === 'sub') return `(local $r i64)\n    (local.set $r (i64.sub ${a} ${b}))\n    (if (i64.lt_s (i64.and (i64.xor ${a} ${b}) (i64.xor ${a} ${r})) (i64.const 0)) (then (return ${bound(a)})))\n    ${r}`
  return [
    '(local $r i64)',
    `(if (i64.eq ${a} (i64.const -1)) (then (return (select ${MAX} (i64.sub (i64.const 0) ${b}) (i64.eq ${b} ${MIN})))))`,
    `(local.set $r (i64.mul ${a} ${b}))`,
    `(if (i64.ne ${a} (i64.const 0)) (then (if (i64.ne (i64.div_s ${r} ${a}) ${b}) (then (return ${bound(`(i64.xor ${a} ${b})`)})))))`,
    r,
  ].join('\n    ')
}
