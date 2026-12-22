// The instructions of a wasm module's functions, in order, with where each is
// in the file: what a source map (sourcemap.ts) gives positions to. It reads
// WebAssembly 2.0, all that encantis and binaryen write (wasm.ts), and
// refuses any other instruction rather than guess how long it is.

export interface Instruction {
  at: number // Its opcode's byte offset in the file
  end: number
  opcode: number // A prefixed one is prefix * 0x1000 + its number
}

export interface FunctionCode {
  start: number // Where its locals are declared, the function's body in the file
  end: number
  instructions: Instruction[]
}

export const IF = 0x04
export const ELSE = 0x05
export const END = 0x0b

// A reader of a module's bytes
export class Reader {
  constructor(readonly bytes: Uint8Array, public at = 0) {}
  byte(): number {
    if (this.at >= this.bytes.length) throw new Error('the wasm module ends in the middle of something')
    return this.bytes[this.at++]
  }
  // An LEB128 number, unsigned; a signed one is as long
  number(): number {
    let value = 0
    for (let scale = 1; ; scale *= 128) {
      const byte = this.byte()
      value += (byte & 127) * scale
      if (byte < 128) return value
    }
  }
  numbers(count: number): void {
    for (let i = 0; i < count; i++) this.number()
  }
  memarg(): void {
    this.numbers(this.number() & 64 ? 2 : 1)
  }
}

// The sections of a module: what each holds, without its id and size
export function sections(wasm: Uint8Array): { id: number; at: number; start: number; end: number }[] {
  const found: { id: number; at: number; start: number; end: number }[] = []
  for (const r = new Reader(wasm, 8); r.at < wasm.length; ) {
    const at = r.at
    const id = r.byte()
    const size = r.number()
    found.push({ id, at, start: r.at, end: r.at + size })
    r.at += size
  }
  return found
}

export function functionsOf(wasm: Uint8Array): FunctionCode[] {
  const code = sections(wasm).find((s) => s.id === 10)
  if (!code) return []
  const r = new Reader(wasm, code.start)
  return Array.from({ length: r.number() }, () => {
    const size = r.number()
    const start = r.at
    const end = start + size
    for (let groups = r.number(); groups > 0; groups--) {
      r.number()
      r.byte()
    }
    const instructions: Instruction[] = []
    while (r.at < end) {
      const at = r.at
      instructions.push({ at, opcode: skipInstruction(r), end: r.at })
    }
    return { start, end, instructions }
  })
}

// Moves past an instruction, and gives its opcode.
function skipInstruction(r: Reader): number {
  const op = r.byte()
  if (op === 0xfc) {
    const sub = r.number()
    // memory.init, data.drop, memory.copy, memory.fill, table.init, elem.drop, table.copy, grow, size, fill
    if (sub > 17) return unknown(op, sub, r)
    if (sub >= 8) r.numbers([2, 1, 2, 1, 2, 1, 2, 1, 1, 1][sub - 8])
    return 0xfc000 + sub
  }
  if (op === 0xfd) {
    const sub = r.number()
    if (sub > 255) return unknown(op, sub, r)
    if (sub <= 11 || sub === 92 || sub === 93) r.memarg()
    else if (sub === 12 || sub === 13) r.at += 16 // v128.const, i8x16.shuffle
    else if (sub >= 21 && sub <= 34) r.byte() // a lane
    else if (sub >= 84 && sub <= 91) {
      r.memarg()
      r.byte()
    }
    return 0xfd000 + sub
  }
  if (op >= 0x28 && op <= 0x3e) r.memarg()
  else if (op === 0x43) r.at += 4 // f32.const
  else if (op === 0x44) r.at += 8 // f64.const
  else if (op === 0x0e) r.numbers(r.number() + 1) // br_table
  else if (op === 0x1c) r.numbers(r.number()) // select of a type
  else if (op === 0x11) r.numbers(2) // call_indirect
  else if (
    (op >= 0x02 && op <= 0x04) || op === 0x0c || op === 0x0d || op === 0x10 || // block, loop, if, br, br_if, call
    (op >= 0x20 && op <= 0x26) || op === 0x3f || op === 0x40 || // variables, tables, memory.size and grow
    op === 0x41 || op === 0x42 || op === 0xd0 || op === 0xd2 // constants, ref.null, ref.func
  ) r.number()
  else if (!(op <= 0x01 || op === ELSE || op === END || op === 0x0f || op === 0x1a || op === 0x1b || (op >= 0x45 && op <= 0xc4) || op === 0xd1)) unknown(op, null, r)
  return op
}

function unknown(op: number, sub: number | null, r: Reader): never {
  throw new Error(`unknown wasm instruction 0x${op.toString(16)}${sub === null ? '' : ` ${sub}`} before byte ${r.at}`)
}
