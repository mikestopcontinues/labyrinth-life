export interface EngineReadinessDeps {
  readonly initWasm: () => Promise<void>;
  readonly initAlphaZeroWeights: () => Promise<void>;
  readonly hasAlphaZeroWeights: () => boolean;
}

/**
 * Memoizes WASM and AlphaZero weight initialization inside the AI worker while
 * clearing the cached weights promise whenever a load rejects OR settles with
 * `!hasAlphaZeroWeights()` (e.g. a transient HTTP/fetch failure caught inside
 * `initEngine`), so later turns automatically retry instead of staying degraded.
 */
export const createEngineReadiness = (deps: EngineReadinessDeps) => {
  let wasmReadyPromise: Promise<void> | null = null;
  let weightsReadyPromise: Promise<void> | null = null;

  return (needAlphaZeroWeights = true): Promise<void> => {
    if (!wasmReadyPromise) {
      const pendingWasm = deps.initWasm().catch((err: unknown) => {
        if (wasmReadyPromise === pendingWasm) {
          wasmReadyPromise = null;
        }
        throw err;
      });
      wasmReadyPromise = pendingWasm;
    }
    if (!needAlphaZeroWeights) {
      return wasmReadyPromise;
    }
    if (!weightsReadyPromise) {
      const pendingWeights = wasmReadyPromise
        .then(() => deps.initAlphaZeroWeights())
        .then(() => {
          if (!deps.hasAlphaZeroWeights() && weightsReadyPromise === pendingWeights) {
            weightsReadyPromise = null;
          }
        })
        .catch((err: unknown) => {
          if (weightsReadyPromise === pendingWeights) {
            weightsReadyPromise = null;
          }
          throw err;
        });
      weightsReadyPromise = pendingWeights;
    }
    return weightsReadyPromise;
  };
};
