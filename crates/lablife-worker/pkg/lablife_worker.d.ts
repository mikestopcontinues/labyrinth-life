/* tslint:disable */
/* eslint-disable */

export function apply_room_event_json(state_json: string, event_json: string): string;

export function compute_canonical_spec_hash(seed_raw: string): string;

export function create_room_state_json(room_id: string, seed_raw: string, max_players: number): string;

export function generate_canonical_deck_json(seed_raw: string): string;

export function list_models_json(): string;

export function resolve_model_entry_json(model_id: string): string;

export function snapshot_room_state_json(state_json: string): string;

export function validate_replay_json(raw_json: string): string;

export function validate_room_id_wasm(room_id: string): string;

export function worker_max_replay_bytes(): number;

export function worker_ruleset_schema_version(): number;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly apply_room_event_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly compute_canonical_spec_hash: (a: number, b: number) => [number, number, number, number];
    readonly create_room_state_json: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly generate_canonical_deck_json: (a: number, b: number) => [number, number, number, number];
    readonly list_models_json: () => [number, number, number, number];
    readonly resolve_model_entry_json: (a: number, b: number) => [number, number, number, number];
    readonly snapshot_room_state_json: (a: number, b: number) => [number, number, number, number];
    readonly validate_replay_json: (a: number, b: number) => [number, number, number, number];
    readonly validate_room_id_wasm: (a: number, b: number) => [number, number, number, number];
    readonly worker_max_replay_bytes: () => number;
    readonly worker_ruleset_schema_version: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
