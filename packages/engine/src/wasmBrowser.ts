import * as wasm from '../dist-wasm/labyrinth_wasm.js';
import wasmUrl from '../dist-wasm/labyrinth_wasm_bg.wasm?url';

let initialized = false;
let initPromise: Promise<void> | null = null;

export const ensureWasmReady = (): typeof wasm => {
  if (!initialized) {
    throw new Error(
      'Labyrinth Life WASM engine is not initialized yet. Await initEngine() before rendering.',
    );
  }
  return wasm;
};

export const initEngine = async (options?: {
  readonly alphazeroWeightsPath?: string;
  readonly alphazeroWeightsUrl?: string;
}): Promise<void> => {
  if (!initialized) {
    if (!initPromise) {
      initPromise = wasm.default({ module_or_path: wasmUrl }).then(() => {
        initialized = true;
      });
    }
    await initPromise;
  }

  if (options?.alphazeroWeightsUrl && !wasm.wasm_has_alphazero_weights()) {
    try {
      const res = await fetch(options.alphazeroWeightsUrl);
      if (res.ok) {
        const buf = await res.arrayBuffer();
        wasm.wasm_load_alphazero_weights(new Uint8Array(buf));
      }
    } catch {
      // Non-fatal: AlphaZero gracefully falls back to Stage-1 Hard if weights are unavailable
    }
  }
};

export const loadAlphaZeroWeights = (bytes: Uint8Array): void => {
  ensureWasmReady().wasm_load_alphazero_weights(bytes);
};

export const hasAlphaZeroWeights = (): boolean =>
  initialized ? wasm.wasm_has_alphazero_weights() : false;
