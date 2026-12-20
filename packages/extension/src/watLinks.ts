// =============================================================================
// Which place in the source each instruction the WAT preview shows comes from,
// and back. The places are those of a source map (@encantis/compiler/places,
// and for an optimized module the CLI's sourcemap.ts), by function and
// instruction; the text shown has the same functions and instructions in the
// same order, whatever its mode. A function where that doesn't hold has none.
// =============================================================================

import { SPLICE } from '@encantis/compiler/codegen';
import { type Place, watFunctions } from '@encantis/compiler/marks';
import { type CompiledProgram, programFunctions } from '@encantis/compiler/places';
import type { Optimizer, RenderedWat, WatDisplayMode } from './wat';

interface LinkedFunction {
  name: string;
  at: number;
  declared: Place | null;
  // By where each starts in the text
  instructions: { at: number; place: Place | null }[];
}

export type WatLinks = LinkedFunction[];

interface ShownFunction {
  name: string;
  at: number;
  instructions: { at: number; name: string }[];
}

// The functions of wabt's flat text, which has an instruction on each line
function flatFunctions(text: string): ShownFunction[] {
  const functions: ShownFunction[] = [];
  for (const m of text.matchAll(/^(?: {2}\(func \$([^\s()]+)| {4,}([a-z][\w.]*)).*$/gm)) {
    if (m[1]) functions.push({ name: m[1], at: m.index + '  (func '.length, instructions: [] });
    else if (m[2] !== 'else' && m[2] !== 'end') functions.at(-1)?.instructions.push({ at: m.index + m[0].search(/\S/), name: m[2] });
  }
  return functions;
}

const nameOf = (instruction: string) => instruction.split(' ', 1)[0];

// The links of a text renderWat made of a program
export async function linksOf(program: CompiledProgram, { text, build }: RenderedWat, mode: WatDisplayMode, optimizer?: Optimizer): Promise<WatLinks> {
  if (!build) return [];
  const own = build.plan ? null : programFunctions(program).functions;
  const placed = own ?? (optimizer ? await optimizer.places({ ...program, ...build }) : []);
  const shown: ShownFunction[] =
    mode === 'flat' ? flatFunctions(text) : watFunctions(text, SPLICE).map(({ name, at, instructions }) => ({ name, at, instructions: instructions.map((i) => ({ at: i.at, name: nameOf(i.text) })) }));
  if (shown.length !== placed.length) return [];
  return shown.map(({ name, at, instructions }, f) => {
    const { declared, places } = placed[f];
    const same = places?.length === instructions.length && (own?.[f].instructions.every((i, n) => nameOf(i.text) === instructions[n].name) ?? true);
    return {
      name,
      at,
      declared,
      instructions: same ? instructions.map((i, n) => ({ at: i.at, place: places?.[n] ?? null })).sort((a, b) => a.at - b.at) : [],
    };
  });
}

// Where what the text has at an offset comes from: a function, at its name or
// in a call of it, its declaration; else the instruction there, the last to
// start before the offset on its line or the first on it.
export function sourceOf(links: WatLinks, text: string, offset: number): Place | null {
  const start = text.lastIndexOf('\n', offset - 1) + 1;
  const end = text.indexOf('\n', offset) < 0 ? text.length : text.indexOf('\n', offset);
  for (const m of text.slice(start, end).matchAll(/\b(func|call) \$([^\s()]+)/g)) {
    const at = start + m.index;
    if (offset < at || offset > at + m[0].length) continue;
    const called = links.find((f) => f.name === m[2]);
    if (called) return called.declared;
  }
  const within = links.filter((f) => f.at < end).at(-1);
  const onLine = (within?.instructions ?? []).filter((i) => i.at >= start && i.at < end);
  if (onLine.length === 0) return within && within.at >= start ? within.declared : null;
  return (onLine.filter((i) => i.at <= offset).at(-1) ?? onLine[0]).place;
}

// The lines of the text whose code comes from lines of a source, as ranges
// [first, last]: those of its instructions, and of a function declared there
// where no instruction is of them
export function linesOf(links: WatLinks, text: string, isSource: (path: string) => boolean, first: number, last: number): [number, number][] {
  const from = (place: Place | null) => place !== null && place.line >= first && place.line <= last && isSource(place.path);
  const code = links.flatMap((f) => f.instructions.filter((i) => from(i.place)).map((i) => i.at));
  const ats = code.length > 0 ? code : links.filter((f) => from(f.declared)).map((f) => f.at);
  const ranges: [number, number][] = [];
  let line = 0;
  let at = 0;
  for (const to of ats.sort((a, b) => a - b)) {
    for (let next = text.indexOf('\n', at); next >= 0 && next < to; next = text.indexOf('\n', at)) {
      line++;
      at = next + 1;
    }
    const before = ranges.at(-1);
    if (before && line <= before[1] + 1) before[1] = line;
    else ranges.push([line, line]);
  }
  return ranges;
}
