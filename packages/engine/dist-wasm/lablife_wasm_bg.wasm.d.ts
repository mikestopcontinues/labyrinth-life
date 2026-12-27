/* tslint:disable */
/* eslint-disable */
export const memory: WebAssembly.Memory;
export const wasm_apply_action: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_choose_ai_action: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
export const wasm_compute_power_value_delta: (a: number, b: number, c: number, d: number) => [number, number, number];
export const wasm_compute_power_value_totals: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_compute_spec_hash: (a: number, b: number) => [number, number, number, number];
export const wasm_create_game: (a: number, b: number) => [number, number, number, number];
export const wasm_generate_deck: (a: number, b: number) => [number, number, number, number];
export const wasm_get_all_board_tiles: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_get_card_tiles: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_get_legal_actions: (a: number, b: number, c: number) => [number, number, number, number];
export const wasm_get_path_connected_neighbors: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number, number];
export const wasm_get_power_specs: () => [number, number, number, number];
export const wasm_get_stealth_shortcuts: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
export const wasm_has_alphazero_weights: () => number;
export const wasm_is_board_connectivity_valid: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number, number];
export const wasm_load_alphazero_weights: (a: number, b: number) => [number, number];
export const wasm_run_simulation: (a: number, b: number) => [number, number, number, number];
export const wasm_step_explorer: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number, number];
export const wasm_validate_invariants: (a: number, b: number) => [number, number, number, number];
export const __wbindgen_externrefs: WebAssembly.Table;
export const __wbindgen_malloc: (a: number, b: number) => number;
export const __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
export const __wbindgen_free: (a: number, b: number, c: number) => void;
export const __externref_table_dealloc: (a: number) => void;
export const __wbindgen_start: () => void;
