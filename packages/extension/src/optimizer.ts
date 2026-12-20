// The optimizer of the WAT preview: the CLI's, with binaryen loaded the first
// time it is used. Both extensions load it from dist/node/binaryen.mjs, the
// one copy the .vsix has, each in its own way.

import { type Binaryen, optimizeByPlan } from '@encantis/cli/src/optimize';
import { mappedFunctions } from '@encantis/cli/src/sourcemap';
import type { Optimizer } from './wat';

export function optimizerWith(importBinaryen: () => Promise<Binaryen>): Optimizer {
  let loading: Promise<Binaryen> | undefined;
  const load = () => {
    // (one that failed is tried again the next time)
    loading ??= importBinaryen().catch((e) => {
      loading = undefined;
      throw e;
    });
    return loading;
  };
  return {
    load: async () => void (await load()),
    optimize: (wasm, level) => optimizeByPlan(wasm, level, load),
    places: async (build) => (await mappedFunctions(build, load)).functions,
  };
}
