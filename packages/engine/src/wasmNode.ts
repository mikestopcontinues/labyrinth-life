import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as wasm from '../dist-wasm/labyrinth_wasm.js';

let initialized = false;

export const ensureWasmReady = (): typeof wasm => {
  if (!initialized) {
    const here = path.dirname(fileURLToPath(import.meta.url));
    const wasmPath = path.resolve(here, '../dist-wasm/labyrinth_wasm_bg.wasm');
    const bytes = fs.readFileSync(wasmPath);
    wasm.initSync({ module: bytes });
    initialized = true;
  }
  return wasm;
};

export const initEngine = async (options?: {
  readonly alphazeroWeightsPath?: string;
  readonly alphazeroWeightsUrl?: string;
}): Promise<void> => {
  const mod = ensureWasmReady();
  if (options?.alphazeroWeightsPath) {
    const bytes = fs.readFileSync(options.alphazeroWeightsPath);
    mod.wasm_load_alphazero_weights(new Uint8Array(bytes));
  }
};

export const loadAlphaZeroWeights = (bytes: Uint8Array): void => {
  ensureWasmReady().wasm_load_alphazero_weights(bytes);
};

export const hasAlphaZeroWeights = (): boolean => ensureWasmReady().wasm_has_alphazero_weights();
