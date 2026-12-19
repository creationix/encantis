// What a number of a generic may be, over every number its comptime value
// parameters may be given. Where the body is checked for no number in
// particular (the checker's checkGenericBody), a question about a number in a
// type (a length, a bound) is answered yes where some number may make it so:
// the least and the most it may be say where none does. A u32 is no u32#(n +
// 1) with n: u16, and is one for the largest n where n: u32.
//
// Each bound errs on the side of more numbers: two uses of one parameter are
// taken apart (n - n may be anything), and an operation not known here may
// give any number. So no number that is right is ever left out.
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
}

// Past every number a type can have in it
const ANY = 1n << 1024n

// How often a parameter was narrowed: what was worked out before is old
let narrowed = 0

export const anyAmount: Amount = { least: () => -ANY, most: () => ANY, atMost: () => {} }

export function fixedAmount(value: bigint): Amount {
  return { least: () => value, most: () => value, atMost: () => {} }
}

// A number a parameter is given: `least` to `most`
export function givenAmount(least: bigint, most: bigint): Amount {
  return {
    least: () => least,
    most: () => most,
    atMost(limit) {
      if (limit >= most) return
      most = limit
      narrowed++
    },
  }
}

// A number that is refused where it is not from `least` to `most`
export function amountWithin(of: Amount, least: bigint, most: bigint): Amount {
  return {
    least: () => (of.least() > least ? of.least() : least),
    most: () => (of.most() < most ? of.most() : most),
    atMost: (limit) => of.atMost(limit < most ? limit : most),
  }
}

// What an operator (or min, max, abs; `neg` is a unary -) gives on whole
// numbers
export function computedAmount(op: string, [a, b = anyAmount]: readonly Amount[]): Amount {
  let at = -1
  let range: readonly [bigint, bigint] = [0n, 0n]
  // An amount can be used twice in each of a chain of sums: each is worked out
  // once for what is known, and asked to be less only once for a limit
  const known = () => {
    if (at !== narrowed) {
      range = within(op, a.least(), a.most(), b.least(), b.most())
      at = narrowed
    }
    return range
  }
  let limited = ANY
  return {
    least: () => known()[0],
    most: () => known()[1],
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
  }
}

function within(op: string, a: bigint, A: bigint, b: bigint, B: bigint): readonly [bigint, bigint] {
  const clamp = (n: bigint) => (n > ANY ? ANY : n < -ANY ? -ANY : n)
  const of = (...all: bigint[]): [bigint, bigint] => [clamp(all.reduce((x, y) => (y < x ? y : x))), clamp(all.reduce((x, y) => (y > x ? y : x)))]
  const few = 4096n
  switch (op) {
    case '+':
      return of(a + b, A + B)
    case '-':
      return of(a - B, A - b)
    case 'neg':
      return [-A, -a]
    case 'abs':
      return a >= 0n ? [a, A] : [0n, A > -a ? A : -a]
    case '*':
      return of(a * b, a * B, A * b, A * B)
    case '/':
      return b > 0n ? of(a / b, a / B, A / b, A / B) : [-ANY, ANY]
    case '%':
      return a >= 0n && b > 0n ? [0n, A < B ? A : B - 1n] : [-ANY, ANY]
    case '<<':
      return a >= 0n && b >= 0n && B <= few ? of(a << b, A << B) : [-ANY, ANY]
    case '>>':
      return a >= 0n && b >= 0n ? [B <= few ? a >> B : 0n, b <= few ? A >> b : 0n] : [-ANY, ANY]
    case '&':
      return a >= 0n && b >= 0n ? [0n, A < B ? A : B] : [-ANY, ANY]
    case 'min':
      return [a < b ? a : b, A < B ? A : B]
    case 'max':
      return [a > b ? a : b, A > B ? A : B]
    default:
      return [-ANY, ANY]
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
