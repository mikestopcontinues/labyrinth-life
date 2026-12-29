import * as wasm from '../dist-wasm/lablife_wasm.js';
import wasmUrl from '../dist-wasm/lablife_wasm_bg.wasm?url';

let initialized = false;
let initPromise: Promise<void> | null = null;
let weightLoadError: string | null = null;

export const isEngineReady = (): boolean => initialized;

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
      initPromise = wasm
        .default({ module_or_path: wasmUrl })
        .then(() => {
          initialized = true;
        })
        .catch((err: unknown) => {
          initPromise = null;
          throw err;
        });
    }
    await initPromise;
  }

  if (options?.alphazeroWeightsUrl && !wasm.wasm_has_alphazero_weights()) {
    try {
      const res = await fetch(options.alphazeroWeightsUrl);
      if (!res.ok) {
        weightLoadError = `Failed to load AlphaZero weights (${String(res.status)} ${res.statusText}) from ${options.alphazeroWeightsUrl}`;
        console.warn('[lablife/engine]', weightLoadError);
        return;
      }
      const buf = await res.arrayBuffer();
      wasm.wasm_load_alphazero_weights(new Uint8Array(buf));
      weightLoadError = null;
    } catch (err: unknown) {
      weightLoadError = err instanceof Error ? err.message : String(err);
      console.warn('[lablife/engine] Failed to load AlphaZero weights:', weightLoadError);
    }
  }
};

const runWeightLoad = (load: () => void): void => {
  try {
    load();
    weightLoadError = null;
  } catch (err: unknown) {
    weightLoadError = err instanceof Error ? err.message : String(err);
    throw err;
  }
};

export const loadAlphaZeroWeights = (bytes: Uint8Array): void => {
  runWeightLoad(() => {
    ensureWasmReady().wasm_load_alphazero_weights(bytes);
  });
};

export const hasAlphaZeroWeights = (): boolean =>
  initialized ? wasm.wasm_has_alphazero_weights() : false;

export const loadModelSlot = (slot: string, bytes: Uint8Array): void => {
  runWeightLoad(() => {
    ensureWasmReady().wasm_load_model_slot(slot, bytes);
  });
};

export const hasModelSlot = (slot: string): boolean =>
  initialized ? wasm.wasm_has_model_slot(slot) : false;

export const lastWeightLoadError = (): string | null => weightLoadError;

let soloWeightLoadError: string | null = null;

export const loadSoloModelSlot = (slot: string, bytes: Uint8Array): void => {
  try {
    ensureWasmReady().wasm_load_solo_model_slot(slot, bytes);
    soloWeightLoadError = null;
  } catch (err: unknown) {
    soloWeightLoadError = err instanceof Error ? err.message : String(err);
    throw err;
  }
};

export const hasSoloModelSlot = (slot: string): boolean =>
  initialized ? wasm.wasm_has_solo_model_slot(slot) : false;

export const lastSoloWeightLoadError = (): string | null => soloWeightLoadError;
