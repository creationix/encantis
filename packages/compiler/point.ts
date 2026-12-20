// The order in which the parts of a program are written, for what runs
// before what (CheckContext.writes). Nothing need stand between two
// statements, `let i = (0)while …`, so an offset alone doesn't say whether it
// is where the one ends or where the next starts. A Point does: what ends at
// an offset is before what starts there. It is no number, so that one is
// never compared with an offset.

declare const point: unique symbol
export type Point = { readonly [point]: true }

const made = (n: number) => n as unknown as Point
const value = (p: Point) => p as unknown as number

export const startAt = (offset: number): Point => made(offset * 2 + 1)
export const endAt = (offset: number): Point => made(offset * 2)
export const NEVER: Point = made(Infinity)

export const offsetOf = (p: Point): number => Math.floor(value(p) / 2)
export const isStart = (p: Point): boolean => value(p) % 2 === 1
export const earliest = (...points: Point[]): Point => made(Math.min(...points.map(value), Infinity))
