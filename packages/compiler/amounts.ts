// What a number of a generic may be, over every number its comptime value
// parameters may be given. Where the body is checked for no number in
// particular (the checker's checkGenericBody), a question about a number in a
// type (a length, a bound) is answered yes where some number may make it so:
// the least and the most it may be say where none does. A u32 is no u32#(n +
// 1) with n: u16, and is one for the largest n where n: u32.
//
// Two amounts are compared by how much the one is more than the other
// (`leastMore`), in which what both are computed from cancels: n + 1 is 1 more
// than n, whatever n is, so no u32#(n + 1) is a u32#n. A sum, a difference or
// a product with a constant is known so (`Form`); anything else (n / 2, n % 4)
// is a number of its own there, as a parameter is.
//
// Each bound errs on the side of more numbers: what is not known here may be
// any number. So no number that is right is ever left out.
//
// A type no memory can hold is an error in every instance that has it, so the
// numbers that make one are none the body is for (`atMost`): the length of an
// [n]u8 beside another field is less than 4294967295. A bound is asked for as
// late as the question is, after the types written around it have said so.

export interface Amount {
  least(): bigint
  most(): bigint
  // Leaves out what would make it more than `limit`
  atMost(limit: bigint): void
  // What it is computed from: two with one key are one number
  readonly key: string
  // It, written in the parameters of the generic being looked at, where it
  // is short and nothing else is in it
  readonly shown?: string
  // It, as a sum, where all it is computed from is known: undefined where it
  // is some number of a range, which another of that range need not be
  readonly form?: Form
  // The amounts computed from it, by what was done (once)
  computed?: Map<string, Amount>
}

// The sum of a constant and of numbers, each as many times as it says. A
// number of it is a parameter, or an operation on them that is no sum.
interface Form {
  readonly terms: ReadonlyMap<Amount, bigint>
  readonly constant: bigint
}
// (a longer one is a number of its own)
const MAX_TERMS = 8

// `a` and `times` as many of `b`
function plus(a: Form, b: Form, times: bigint): Form | undefined {
  const terms = new Map(a.terms)
  for (const [of, n] of b.terms) {
    const sum = (terms.get(of) ?? 0n) + n * times
    if (sum === 0n) terms.delete(of)
    else terms.set(of, sum)
  }
  return terms.size > MAX_TERMS ? undefined : { terms, constant: a.constant + b.constant * times }
}
const NO_TERMS: ReadonlyMap<Amount, bigint> = new Map()
const NOTHING: Form = { terms: NO_TERMS, constant: 0n }

function sumOf(op: string, a: Form, b: Form): Form | undefined {
  if (op === '+') return plus(a, b, 1n)
  if (op === '-') return plus(a, b, -1n)
  if (op === 'neg') return plus(NOTHING, a, -1n)
  if (op === '*' && b.terms.size === 0) return plus(NOTHING, a, b.constant)
  if (op === '*' && a.terms.size === 0) return plus(NOTHING, b, a.constant)
  return undefined
}

// The least and the most a sum may be
function rangeOf(form: Form): [bigint, bigint] {
  let [least, most] = [form.constant, form.constant]
  for (const [of, n] of form.terms) {
    const [low, high] = n > 0n ? [of.least(), of.most()] : [of.most(), of.least()]
    least = least <= -ANY || low <= -ANY || low >= ANY ? -ANY : least + low * n
    most = most >= ANY || high <= -ANY || high >= ANY ? ANY : most + high * n
  }
  return [least, most]
}

// The least that `a` is more than `b` by, for any number: more than 0 where it
// is more for every one
export function leastMore(a: Amount, b: Amount): bigint {
  const apart = a.least() <= -ANY || b.most() >= ANY ? -ANY : a.least() - b.most()
  const form = a.form && b.form && plus(a.form, b.form, -1n)
  const least = form ? rangeOf(form)[0] : -ANY
  return least > apart ? least : apart
}
// Whether some number may make them one
export function mayMeet(a: Amount, b: Amount): boolean {
  return leastMore(a, b) <= 0n && leastMore(b, a) <= 0n
}

// Past every number a type can have in it: a bound this far out is none, and
// one computed from it is none either
const ANY = 1n << 1024n

// How often a parameter was narrowed: what was worked out before is old
let narrowed = 0

function rangeAmount(least: bigint, most: bigint, shown?: string): Amount {
  return { least: () => least, most: () => most, atMost: () => {}, key: least === most ? `${least}` : `${least}..${most}`, shown, form: least === most ? { terms: NO_TERMS, constant: least } : undefined }
}

export const anyAmount: Amount = { ...rangeAmount(-ANY, ANY), key: 'any' }

export function fixedAmount(value: bigint): Amount {
  return rangeAmount(value, value, value < 0n ? `(${value})` : `${value}`)
}

// The number a parameter is given: `least` to `most`
let given = 0
export function givenAmount(name: string, least: bigint, most: bigint): Amount {
  const amount: Amount = {
    least: () => least,
    most: () => most,
    atMost(limit) {
      if (limit >= most) return
      most = limit
      narrowed++
    },
    key: `#${++given}`,
    shown: name,
    form: { terms: new Map([[{ least: () => least, most: () => most, atMost: () => {}, key: name }, 1n]]), constant: 0n },
  }
  return amount
}

// A number that is refused where it is not from `least` to `most`
export function amountWithin(of: Amount, least: bigint, most: bigint): Amount {
  if (of.key[0] !== '#') return rangeAmount(of.least() > least ? of.least() : least, of.most() < most ? of.most() : most, of.shown)
  return once(of, `${of.key} in ${least}..${most}`, (key) => ({
    least: () => (of.least() > least ? of.least() : least),
    most: () => (of.most() < most ? of.most() : most),
    atMost: (limit) => of.atMost(limit < most ? limit : most),
    key,
    shown: of.shown,
    form: of.form,
  }))
}

// What an operator (or min, max, abs; `neg` is a unary -) gives on whole
// numbers. One operation on one number is one amount, so that a type that
// doubles its number at each of twenty levels has twenty of them.
export function computedAmount(op: string, [a, b = anyAmount]: readonly Amount[]): Amount {
  const unary = op === 'neg' || op === 'abs'
  // (the one that is less, or more, for every number)
  if (op === 'min' || op === 'max') {
    if (leastMore(b, a) >= 0n) return op === 'min' ? a : b
    if (leastMore(a, b) >= 0n) return op === 'min' ? b : a
  }
  // (a step on numbers of the source is the number it gives)
  const fixed = !unary && a.form?.terms.size === 0 && b.form?.terms.size === 0 ? sumOf(op, a.form, b.form) : undefined
  if (fixed) return fixedAmount(fixed.constant)
  const shown = shownOf(op, a.shown, unary ? '' : b.shown)
  // (of no parameter, it is what it is)
  const of = a.key[0] === '#' ? a : b
  if (of.key[0] !== '#') return rangeAmount(...within(op, a.least(), a.most(), b.least(), b.most()), shown)
  return once(of, unary ? `${op} ${a.key}` : `${a.key} ${op} ${b.key}`, (key) => operation(op, a, b, key, shown))
}

// The one amount of a form that has `of` in it. `of` itself holds it: a long
// sum is a chain of amounts, and through a WeakMap the garbage collector would
// go over all of them again for each link of it.
function once(of: Amount, form: string, make: (key: string) => Amount): Amount {
  of.computed ??= new Map()
  const made = of.computed
  let amount = made.get(form)
  if (!amount) {
    amount = make(`#${++given}`)
    made.set(form, amount)
  }
  return amount
}

// (as it stands in a longer one)
const SHOWN = 24
function shownOf(op: string, a: string | undefined, b: string | undefined): string | undefined {
  if (a === undefined || b === undefined) return undefined
  const text = op === 'neg' ? `(-${a})` : op === 'abs' ? `abs(${a})` : op === 'min' || op === 'max' ? `${op}(${a}, ${b})` : `(${a} ${op} ${b})`
  return text.length > SHOWN ? undefined : text
}

function operation(op: string, a: Amount, b: Amount, key: string, shown: string | undefined): Amount {
  let at = -1
  let range: readonly [bigint, bigint] = [0n, 0n]
  // Each is worked out once for what is known, and asked to be less only
  // once for a limit
  const unary = op === 'neg' || op === 'abs'
  const whole = a.form && (unary || b.form) ? a.form : undefined
  const sum = whole && sumOf(op, whole, unary ? NOTHING : (b.form as Form))
  const known = () => {
    if (at !== narrowed) {
      range = within(op, a.least(), a.most(), b.least(), b.most())
      if (sum) {
        const [least, most] = rangeOf(sum)
        range = [least > range[0] ? least : range[0], most < range[1] ? most : range[1]]
      }
      at = narrowed
    }
    return range
  }
  let limited = ANY
  const [least, most] = [() => known()[0], () => known()[1]]
  return {
    least,
    most,
    atMost(limit) {
      if (limit >= limited || limit < 0n) return
      limited = limit
      if (op === '+') {
        a.atMost(limit - b.least())
        b.atMost(limit - a.least())
      } else if (op === '-') a.atMost(limit + b.most())
      else if (op === '*') {
        if (b.least() > 0n) a.atMost(limit / b.least())
        if (a.least() > 0n) b.atMost(limit / a.least())
      }
    },
    key,
    shown,
    form: sum ?? (whole && { terms: new Map([[{ least, most, atMost: () => {}, key }, 1n]]), constant: 0n }),
  }
}

const UNKNOWN: [bigint, bigint] = [-ANY, ANY]

// The least and the most of an operation on a number from `a` to `A` and one
// from `b` to `B`. A least of -ANY and a most of ANY are none: nothing is
// computed with them.
function within(op: string, a: bigint, A: bigint, b: bigint, B: bigint): [bigint, bigint] {
  const clamp = (n: bigint) => (n > ANY ? ANY : n < -ANY ? -ANY : n)
  const range = (least: bigint | null, most: bigint | null): [bigint, bigint] => [least === null ? -ANY : clamp(least), most === null ? ANY : clamp(most)]
  const bounded = a > -ANY && A < ANY && b > -ANY && B < ANY
  const of = (...all: bigint[]) => (bounded ? range(all.reduce((x, y) => (y < x ? y : x)), all.reduce((x, y) => (y > x ? y : x))) : UNKNOWN)
  const positive = a >= 0n && b >= 0n
  const few = 4096n
  switch (op) {
    case '+':
      return range(a === -ANY || b === -ANY ? null : a + b, A === ANY || B === ANY ? null : A + B)
    case '-':
      return within('+', a, A, -B, -b)
    case 'neg':
      return [-A, -a]
    case 'abs':
      return a >= 0n ? [a, A] : [0n, A > -a ? A : -a]
    case '*':
      return positive ? range(a * b, A === ANY || B === ANY ? null : A * B) : of(a * b, a * B, A * b, A * B)
    case '/':
      if (b <= 0n) return UNKNOWN
      return positive ? range(B === ANY ? 0n : a / B, A === ANY ? null : A / b) : of(a / b, a / B, A / b, A / B)
    case '%':
      return positive && b > 0n ? [0n, B === ANY || A < B ? A : B - 1n] : UNKNOWN
    case '<<':
      return positive ? range(b <= few ? a << b : a, A === ANY || B > few ? null : A << B) : UNKNOWN
    case '>>':
      return positive ? range(B <= few ? a >> B : 0n, A === ANY ? null : b <= few ? A >> b : 0n) : UNKNOWN
    case '&':
      return positive ? [0n, A < B ? A : B] : UNKNOWN
    case 'min':
      return [a < b ? a : b, A < B ? A : B]
    case 'max':
      return [a > b ? a : b, A > B ? A : B]
    default:
      return UNKNOWN
  }
}

// The amount of what is written with a number in it: of an array type the
// length, of a ranged integer the bound, and of the number given for a
// parameter itself. Held apart from them, so a copy that is of another number
// has none, and may be any.
const amounts = new WeakMap<object, Amount>()
export function amountOf(of: object): Amount {
  return amounts.get(of) ?? anyAmount
}
export function setAmount<T extends object>(of: T, amount: Amount): T {
  amounts.set(of, amount)
  return of
}
// `to` is of the number `from` is
export function sameAmount<T extends object>(to: T, from: object): T {
  const amount = amounts.get(from)
  return amount ? setAmount(to, amount) : to
}
