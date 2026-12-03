# examples-oracle

Oracles for the programs in `examples/`, written while those were made idiomatic (base f5b2f97). Each
calls the exports of a built `.wasm` and compares with an independent answer; review oracles compare the
base build and the new build as well. `wasm-info.ts` is a small wasm binary reader they share (types,
imports, exports, memory and data segments).

| oracle | example | answer it compares with | run |
| --- | --- | --- | --- |
| `hashes/check-hashes.ts` | crypto hashes (SHA-1, SHA-2, BLAKE2b, xxHash32/64) | `node:crypto`, `@noble/hashes` (BLAKE2b-256), a JS xxHash; lengths 0..300 and around block boundaries, aligned and not | `bun check-hashes.ts <kind> <file.wasm> [--seed N]` |
| `hashes/review-oracle.ts` | the same | the reviewer's own reference: lengths 0..1100 at all 8 alignments, 3000 calls in a row, edge seeds; with `--base`, the base build | `bun review-oracle.ts <kind> <file.wasm> [--seed N] [--base base.wasm]` |
| `crypto-misc/check-crypto.ts` | Gimli, Gimli-Hash, xoroshiro128+, base64url | a JS port from the C sources, `Buffer` | `bun check-crypto.ts <kind> <file.wasm> [--seed N] [--state-at A]` |
| `ed25519/oracle.ts` | ed25519 | `node:crypto` (OpenSSL Ed25519) and RFC 8032 7.1 vectors | `bun oracle.ts <ed25519.wasm> [--keys N] [--seed S] [--max-len L] [--json]` |
| `math-generics/sort-oracle.ts` | generics/sort | JavaScript's stable sort, base build | `bun sort-oracle.ts <base.wasm> <new.wasm>` |
| `math-generics/trig-oracle.ts` | math/trig, write-float | JS `Math`, base build | `bun trig-oracle.ts trig <base.wasm> <new.wasm>` (or `float`) |
| `math-generics/vec-oracle.ts` | generics/vec, methods | a JS model, base build | `bun vec-oracle.ts <base.wasm> <new.wasm> vec [sequences] [seed]` (or `methods`) |
| `math-generics/set-oracle.ts` | generics/set | a JS model (open addressing, same hashes), base build | `bun set-oracle.ts <base.wasm> <new.wasm> [sequences] [seed]` |
| `types/linked-list-oracle.ts` | types/linked-list | structured inputs in memory, base build | `bun linked-list-oracle.ts <base-mem.wasm> <new-mem.wasm> [cases]` |
| `types/pointer-globals-oracle.ts` | types/pointer-globals | scripted calls, base build | `bun pointer-globals-oracle.ts <base-x.wasm> <new-x.wasm>` |

The hash oracles import `@noble/hashes/blake2.js`: run them where that package resolves (`bun add -d
@noble/hashes` in a scratch folder). The review oracles for vec, set, linked-list and pointer-globals take
probe builds with extra exports (wrappers appended to copies of the example, or memory and globals exported
with wasm-dis/wasm-as), as their header comments say.

Seeds: each oracle's default seed (1, 7, 12345, 99 or 777, in the file) and the `--seed` values of the review
runs, which were not recorded. Commits: the example groups' branches of 20 November 2026: hashes 4f3f3dc
(review 27fd155), crypto-misc 00f9777, ed25519 bcc0a9b, math and generics d9f7a52 (review 10827e4), types
896c14d (review 35aef5a), all from base f5b2f97. wabt 1.0.39 (binaryen 129.0.0 for wasm-dis/wasm-as).
