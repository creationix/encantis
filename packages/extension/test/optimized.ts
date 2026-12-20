// Writes programs into a folder, each with the text the WAT preview must show
// for it optimized (<name>.optimize.wat, <name>.release.wat), made here, out
// of the editor: what the desktop and the web show is compared with it.
//   bun packages/extension/test/optimized.ts <folder>

import { mkdirSync, writeFileSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';
import { optimizerWith } from '../src/optimizer';
import { compileToWat, renderWat } from '../src/wat';

const examples = resolve(import.meta.dir, '../../../examples');
const programs = ['generics/sort.ents', 'browser/starter.ents', 'browser/lantern.ents'];
const optimizer = optimizerWith(async () => (await import('binaryen')).default);

const folder = resolve(process.argv[2]);
mkdirSync(folder, { recursive: true });
for (const program of programs) {
  const source = await readFile(join(examples, program), 'utf8');
  const compiled = await compileToWat(join(folder, basename(program)), async (path) => (path === join(folder, basename(program)) ? source : null), false);
  if ('error' in compiled) throw new Error(`${program}: ${compiled.error}`);
  writeFileSync(join(folder, basename(program)), source);
  for (const level of ['optimize', 'release'] as const) {
    const { text, wasmSize } = await renderWat(compiled.wat, 'folded', level, optimizer);
    if (wasmSize === null || !text.includes('(func ')) throw new Error(`${program} at ${level}: ${text.split('\n').at(-1)}`);
    writeFileSync(join(folder, `${basename(program, '.ents')}.${level}.wat`), text);
  }
}
