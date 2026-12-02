// Builds the Rust language server and compiler (crates/encantis-wasm) for
// WebAssembly into wasm/: encantis_wasm_bg.wasm, and the JavaScript that
// wasm-bindgen writes for it (encantis_wasm.js, with its types), which
// src/wasm.ts imports. Run with `bun scripts/wasm.ts`; scripts/bundle.ts
// runs it first.
//
// Needs cargo with the wasm32-unknown-unknown target, and the wasm-bindgen
// command of the version the crate depends on:
//
//   rustup target add wasm32-unknown-unknown
//   cargo install wasm-bindgen-cli --version <version> --locked

import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');
const repo = join(root, '..', '..');
export const wasmDir = join(root, 'wasm');
export const wasmFile = join(wasmDir, 'encantis_wasm_bg.wasm');

function run(cmd: string[], cwd: string, env: Record<string, string> = {}): string {
  let proc: ReturnType<typeof Bun.spawnSync>;
  try {
    proc = Bun.spawnSync(cmd, { cwd, env: { ...process.env, ...env }, stdout: 'pipe', stderr: 'inherit' });
  } catch {
    console.error(`wasm: ${cmd[0]} was not found (see the header of packages/extension/scripts/wasm.ts)`);
    process.exit(1);
  }
  if (proc.exitCode !== 0) {
    console.error(`wasm: failed: ${cmd.join(' ')}`);
    process.exit(1);
  }
  return proc.stdout.toString();
}

export function buildWasm(): void {
  // The version of wasm-bindgen the crate is built with, from Cargo.lock
  const lock = readFileSync(join(repo, 'Cargo.lock'), 'utf8');
  const wanted = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock)?.[1];
  const found = run(['wasm-bindgen', '--version'], repo).trim().split(' ')[1];
  if (!wanted || found !== wanted) {
    console.error(`wasm: wasm-bindgen is ${found}, and the crate is built with ${wanted}: cargo install wasm-bindgen-cli --version ${wanted} --locked`);
    process.exit(1);
  }

  // No debug info: wasm-bindgen would drop it, after cargo took its time.
  run(['cargo', 'build', '--release', '--locked', '-p', 'encantis-wasm', '--target', 'wasm32-unknown-unknown'], repo, { CARGO_PROFILE_RELEASE_DEBUG: '0' });
  const meta = JSON.parse(run(['cargo', 'metadata', '--format-version', '1', '--no-deps', '--locked'], repo)) as { target_directory: string };
  const built = join(meta.target_directory, 'wasm32-unknown-unknown', 'release', 'encantis_wasm.wasm');

  rmSync(wasmDir, { recursive: true, force: true });
  run(['wasm-bindgen', '--target', 'web', '--out-dir', wasmDir, built], repo);

  // What wasm-bindgen writes makes one instance, once. After a trap (a
  // panic of the compiler, a stack that ran out) an instance is of no use:
  // its stack pointer is where the trap left it. So `initSync` is let make
  // another (src/wasm.ts, `restart`).
  const glue = join(wasmDir, 'encantis_wasm.js');
  const text = readFileSync(glue, 'utf8');
  const once = 'function initSync(module) {\n    if (wasm !== undefined) return wasm;\n';
  if (!text.includes(once)) {
    console.error('wasm: the glue of wasm-bindgen is not as scripts/wasm.ts expects it (initSync)');
    process.exit(1);
  }
  writeFileSync(glue, text.replace(once, 'function initSync(module) {\n'));
  console.log(`wasm: wasm/encantis_wasm_bg.wasm ${(Bun.file(wasmFile).size / 1024 / 1024).toFixed(2)} MB`);
}

if (import.meta.main) buildWasm();
