// An independent model of float constants, from reference 2.10 and 3.1 only:
// each expression's type at its use, its value computed step by step in that
// type (each step rounded to it), then widened to the slot.

// --- exact decimal to f32, round half to even (no double rounding) ---
function parseDecimal(text) {
  // returns { neg, num: BigInt, den: BigInt }
  let s = text.trim()
  let neg = false
  if (s[0] === '-') { neg = true; s = s.slice(1) }
  let [mant, exp] = s.toLowerCase().split('e')
  let e = exp ? Number(exp) : 0
  let [ip, fp = ''] = mant.split('.')
  let digits = (ip + fp).replace(/^0+/, '') || '0'
  e -= fp.length
  let num = BigInt(digits)
  let den = 1n
  if (e >= 0) num *= 10n ** BigInt(e)
  else den = 10n ** BigInt(-e)
  return { neg, num, den }
}

function roundDiv(n, d) {
  // round n/d to nearest integer, ties to even (n, d > 0)
  const q = n / d, r = n - q * d
  const twice = 2n * r
  if (twice > d) return q + 1n
  if (twice < d) return q
  return q % 2n === 0n ? q : q + 1n
}

export function decimalToF32(text) {
  const { neg, num, den } = parseDecimal(text)
  if (num === 0n) return neg ? -0 : 0
  // find e with 2^e <= num/den < 2^(e+1)
  let e = num.toString(2).length - den.toString(2).length
  const ge = (a, b) => a >= b
  const pow2 = (k) => (k >= 0 ? [2n ** BigInt(k), 1n] : [1n, 2n ** BigInt(-k)])
  const cmp = (k) => { const [p, q] = pow2(k); return num * q >= p * den }
  while (!cmp(e)) e--
  while (cmp(e + 1)) e++
  let shift
  if (e < -126) shift = 149 // subnormal: units of 2^-149
  else shift = 23 - e
  // m = round(num/den * 2^shift)
  let n = num, d = den
  if (shift >= 0) n = n * 2n ** BigInt(shift)
  else d = d * 2n ** BigInt(-shift)
  let m = roundDiv(n, d)
  let v = Number(m) * Math.pow(2, -shift)
  if (shift > 1000) v = Number(m) / Math.pow(2, shift)
  // Number(m) is exact (m < 2^25); the scaling by a power of two is exact unless out of range
  if (!Number.isFinite(v) || v >= 3.4028235677973366e38) v = Infinity
  v = Math.fround(v) === v ? v : NaN // should be exact
  return neg ? -v : v
}

export const F32MAX = 3.4028234663852886e38

// Types: 'uf' untyped float, 'ui' untyped int, 'f32', 'f64', 'u8', 'u16', 'i16', 'i32', 'u32'
const INT_T = new Set(['u8', 'u16', 'i16', 'i32', 'u32'])
const FLOAT_T = new Set(['f32', 'f64'])
export const isUntyped = (t) => t === 'uf' || t === 'ui'

// widens(from, to): implicit widening per 2.10
export function widens(from, to) {
  if (from === to) return true
  if (from === 'f32' && to === 'f64') return true
  if (to === 'f32') return from === 'u8' || from === 'u16' || from === 'i16'
  if (to === 'f64') return ['u8', 'u16', 'i16', 'i32', 'u32'].includes(from)
  const order = { u8: 1, u16: 2, u32: 3 }
  return false
}

function wider(a, b) {
  if (widens(a, b)) return b
  if (widens(b, a)) return a
  return null
}

export class Invalid extends Error {}
export class KnownBug extends Error {}

// Expression nodes:
// { k: 'lit', text, float: bool }       untyped literal
// { k: 'ann', e, t }                     e:T
// { k: 'def', d }                        use of def d = { name, t|null, e }
// { k: 'neg', e }
// { k: 'bin', op, l, r }
// { k: 'grp', e }

export function typeOf(e) {
  switch (e.k) {
    case 'lit': return e.float ? 'uf' : 'ui'
    case 'ann': {
      const inner = typeOf(e.e)
      if (!isUntyped(inner) && !widens(inner, e.t)) throw new Invalid(`ann ${inner} to ${e.t}`)
      return e.t
    }
    case 'def': return e.d.t ? typeOf({ k: 'ann', e: e.d.e, t: e.d.t }) : typeOf(e.d.e)
    case 'neg': {
      const t = typeOf(e.e)
      if (INT_T.has(t)) throw new Invalid('neg of typed int')
      return t
    }
    case 'grp': return typeOf(e.e)
    case 'bin': {
      const a = typeOf(e.l), b = typeOf(e.r)
      if (isUntyped(a) && isUntyped(b)) return a === 'uf' || b === 'uf' ? 'uf' : 'ui'
      if (isUntyped(a) || isUntyped(b)) {
        const t = isUntyped(a) ? b : a
        const u = isUntyped(a) ? a : b
        if (INT_T.has(t)) {
          // A float literal beside an integer value: an f64 operation if the
          // integer widens to f64. Keep the generator off it.
          throw new Invalid('untyped beside typed int')
        }
        return t
      }
      if (INT_T.has(a) && INT_T.has(b)) throw new Invalid('int op int')
      const w = wider(a, b)
      if (!w) throw new Invalid(`no common type ${a} ${b}`)
      if (INT_T.has(w)) throw new Invalid('int result')
      return w
    }
  }
}

function hasFloatLit(e) {
  switch (e.k) {
    case 'lit': return e.float
    case 'ann': return false // typed: not part of the untyped constant
    case 'def': return e.d.t ? false : hasFloatLit(e.d.e)
    case 'neg': case 'grp': return hasFloatLit(e.e)
    case 'bin': return hasFloatLit(e.l) || hasFloatLit(e.r)
  }
}

const roundTo = (t, v) => (t === 'f32' ? Math.fround(v) : v)
const LIMIT = { f32: 2 ** 24, f64: 2 ** 53 }

// Checks of an untyped constant expression (2.10): with a float literal in
// it, each integer literal on its own; integers alone, each step's exact
// value. `T` is the float or int type it meets.
function checkUntyped(e, T, intsAlone) {
  const walk = (x) => {
    switch (x.k) {
      case 'lit': {
        if (x.float) {
          if (!FLOAT_T.has(T)) throw new Invalid('float const in int')
          return null
        }
        const n = BigInt(x.text)
        if (FLOAT_T.has(T) && (n > BigInt(LIMIT[T]) || n < -BigInt(LIMIT[T]))) throw new Invalid(`int ${n} not exact in ${T}`)
        return n
      }
      case 'def': return walk(x.d.e)
      case 'grp': return walk(x.e)
      case 'neg': { const v = walk(x.e); return v === null ? null : -v }
      case 'bin': {
        const a = walk(x.l), b = walk(x.r)
        if (a === null || b === null) return null
        let v
        switch (x.op) {
          case '+': v = a + b; break
          case '-': v = a - b; break
          case '*': v = a * b; break
          default: return null
        }
        if (intsAlone && FLOAT_T.has(T) && (v > BigInt(LIMIT[T]) || v < -BigInt(LIMIT[T]))) throw new Invalid(`int step ${v} not exact in ${T}`)
        return v
      }
    }
  }
  walk(e)
}

// The value of e computed in type T (T a float type). Returns a JS number
// that T holds exactly.
export function evalIn(e, T) {
  const own = typeOf(e)
  if (isUntyped(own)) {
    checkUntyped(e, T, !hasFloatLit(e))
    return evalSteps(e, T)
  }
  if (!widens(own, T)) throw new Invalid(`${own} to ${T}`)
  if (INT_T.has(own)) return evalInt(e)
  return evalSteps(e, own) // in its own type, then widened (exact)
}

function evalInt(e) {
  switch (e.k) {
    case 'ann': return e.e.k === 'lit' ? Number(BigInt(e.e.text)) : evalInt(e.e)
    case 'def': return e.d.t ? evalInt({ k: 'ann', e: e.d.e, t: e.d.t }) : evalInt(e.d.e)
    case 'grp': return evalInt(e.e)
  }
  throw new Invalid('int expr')
}

function hasNeg(e) {
  switch (e.k) {
    case 'neg': return e.e.k !== 'lit' || hasNeg(e.e)
    case 'grp': return hasNeg(e.e)
    case 'def': return hasNeg(e.d.e)
    case 'bin': return hasNeg(e.l) || hasNeg(e.r)
  }
  return false
}

function intValue(e) {
  switch (e.k) {
    case 'lit': return BigInt(e.text)
    case 'def': return intValue(e.d.e)
    case 'grp': return intValue(e.e)
    case 'neg': return -intValue(e.e)
    case 'bin': {
      const a = intValue(e.l), b = intValue(e.r)
      if (e.op === '+') return a + b
      if (e.op === '-') return a - b
      if (e.op === '*') return a * b
    }
  }
  throw new Invalid('int value')
}

// steps of e in float type T; e's own type is untyped or T, or narrower
function evalSteps(e, T) {
  switch (e.k) {
    case 'lit': {
      if (e.float) {
        const v = T === 'f32' ? decimalToF32(e.text) : Number(e.text)
        if (!Number.isFinite(v)) throw new KnownBug('literal beyond the range of its type')
        return v
      }
      return Number(BigInt(e.text))
    }
    case 'ann': {
      if (e.t === T) return evalIn(e.e, T)
      return evalIn(e, T)
    }
    case 'def': {
      if (e.d.t) return evalSteps({ k: 'ann', e: e.d.e, t: e.d.t }, T)
      return evalSteps(e.d.e, T)
    }
    case 'grp': return evalSteps(e.e, T)
    case 'neg': {
      const own = typeOf(e.e)
      // An integer constant negated is an integer: -0 is 0 (the parser folds
      // it into the literal), in any type it is used as.
      if (own === 'ui' && e.e.k === 'lit') return Number(-BigInt(intValue(e.e)))
      return -(isUntyped(own) || own === T ? evalSteps(e.e, T) : evalIn(e.e, T))
    }
    case 'bin': {
      const own = typeOf(e)
      if (!isUntyped(own) && own !== T) return evalIn(e, T)

      const typedHere = !isUntyped(own)
      const sub = (x) => {
        const t = typeOf(x)
        if (typedHere && isUntyped(t)) checkUntyped(x, T, !hasFloatLit(x))
        return isUntyped(t) || t === T ? evalSteps(x, T) : evalIn(x, T)
      }
      const a = sub(e.l), b = sub(e.r)
      let v
      switch (e.op) {
        case '+': v = a + b; break
        case '-': v = a - b; break
        case '*': v = a * b; break
        case '/': v = a / b; break
      }
      return roundTo(T, v)
    }
  }
}

// The value an expression has in a slot of type S (a float type)
export function valueIn(e, S) {
  const own = typeOf(e)
  if (!isUntyped(own) && !widens(own, S)) throw new Invalid(`${own} into ${S}`)
  return evalIn(e, S)
}

export function show(e) {
  switch (e.k) {
    case 'lit': return e.text
    case 'ann': return `${e.e.k === 'def' ? '(' + show(e.e) + ')' : atom(e.e)}:${e.t}`
    case 'def': return e.d.name
    case 'neg': return `-${atom(e.e)}`
    case 'grp': return `(${show(e.e)})`
    case 'bin': return `${showL(e.l, e.op)} ${e.op} ${showR(e.r, e.op)}`
  }
}
const prec = { '+': 1, '-': 1, '*': 2, '/': 2 }
function atom(e) {
  // what can stand before ':' or after unary '-'
  if (e.k === 'lit' && !e.text.startsWith('-')) return e.text
  if (e.k === 'def' || e.k === 'grp') return show(e)
  return `(${show(e)})`
}
function showL(e, op) {
  if (e.k === 'bin' && prec[e.op] < prec[op]) return `(${show(e)})`
  return show(e)
}
function showR(e, op) {
  if (e.k === 'bin' && prec[e.op] <= prec[op]) return `(${show(e)})`
  return show(e)
}
