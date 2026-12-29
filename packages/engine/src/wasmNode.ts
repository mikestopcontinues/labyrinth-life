import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as wasm from '../dist-wasm/lablife_wasm.js';

let initialized = false;
let weightLoadError: string | null = null;

export const isEngineReady = (): boolean => initialized;

export const ensureWasmReady = (): typeof wasm => {
  if (!initialized) {
    const here = path.dirname(fileURLToPath(import.meta.url));
    const wasmPath = path.resolve(here, '../dist-wasm/lablife_wasm_bg.wasm');
    const bytes = fs.readFileSync(wasmPath);
    wasm.initSync({ module: bytes });
    initialized = true;
  }
  return wasm;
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

export const initEngine = (options?: {
  readonly alphazeroWeightsPath?: string;
  readonly alphazeroWeightsUrl?: string;
}): Promise<void> => {
  try {
    const mod = ensureWasmReady();
    if (options?.alphazeroWeightsPath) {
      const weightsPath = options.alphazeroWeightsPath;
      runWeightLoad(() => {
        const bytes = fs.readFileSync(weightsPath);
        mod.wasm_load_alphazero_weights(new Uint8Array(bytes));
      });
    }
    return Promise.resolve();
  } catch (err: unknown) {
    return Promise.reject(err instanceof Error ? err : new Error(String(err)));
  }
};

export const loadAlphaZeroWeights = (bytes: Uint8Array): void => {
  runWeightLoad(() => {
    ensureWasmReady().wasm_load_alphazero_weights(bytes);
  });
};

export const hasAlphaZeroWeights = (): boolean => ensureWasmReady().wasm_has_alphazero_weights();

export const loadModelSlot = (slot: string, bytes: Uint8Array): void => {
  runWeightLoad(() => {
    ensureWasmReady().wasm_load_model_slot(slot, bytes);
  });
};

export const hasModelSlot = (slot: string): boolean => ensureWasmReady().wasm_has_model_slot(slot);

export const lastWeightLoadError = (): string | null => weightLoadError;
