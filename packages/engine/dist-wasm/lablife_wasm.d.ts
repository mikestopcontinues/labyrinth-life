/* tslint:disable */
/* eslint-disable */

/**
 * Stateful WASM handle over `lablife_rules::GameSession` eliminating per-click full-state JSON
 * marshaling and exposing 1-click schema-versioned `GameReplay` export/import, non-mutating
 * previews, deterministic rewind, and zero-card-copy graph queries.
 */
export class WasmGameSession {
    free(): void;
    [Symbol.dispose](): void;
    action_count(): number;
    all_board_tiles_json(board_override_json?: string | null): string;
    apply_action_and_state_json(action_json: string, include_cards: boolean): string;
    apply_action_json(action_json: string): string;
    card_tiles_json(placed_json: string): string;
    choose_ai_action_json(difficulty: string, rng_seed: string, alphazero_sims: number, model_slot?: string | null): string;
    events_json(): string;
    static from_replay_json(replay_json: string): WasmGameSession;
    static from_replay_with_options_json(replay_json: string, players_json?: string | null, deck_json?: string | null): WasmGameSession;
    is_board_connectivity_valid(touched_json: string, board_override_json?: string | null): boolean;
    is_game_over(): boolean;
    legal_actions_json(max_actions: number): string;
    constructor(request_json: string);
    path_connected_neighbors_json(key: string, board_override_json?: string | null): string;
    preview_action_json(action_json: string, include_cards: boolean): string;
    preview_legal_actions_json(action_json: string, max_actions: number): string;
    rewind_to(action_count: number, include_cards: boolean): string;
    state_json(include_cards: boolean): string;
    stealth_shortcuts_json(pos_json: string, stealth_mode_json?: string | null, board_override_json?: string | null): string;
    step_explorer_json(explorer_json: string, board_override_json?: string | null): string;
    to_replay_json(): string;
    validate_invariants_json(): string;
}

/**
 * Stateful WASM handle over `lablife_solo::SoloSession` providing strict legality validation,
 * deterministic event synthesis, rewind, replay export/import, invariant checking, and optional
 * neural/heuristic hint actions across all 8 playable 1P solo presets (`v7` + `wave1`).
 */
export class WasmSoloSession {
    free(): void;
    [Symbol.dispose](): void;
    action_count(): number;
    apply_action_and_state_json(action_json: string, include_cards: boolean): string;
    apply_action_json(action_json: string): string;
    choose_hint_action_json(difficulty: string, rng_seed: string, sims: number, model_slot?: string | null): string;
    events_json(): string;
    static from_replay_json(replay_json: string, deck_json?: string | null): WasmSoloSession;
    is_game_over(): boolean;
    legal_actions_json(max_actions: number): string;
    constructor(seed: string, preset_id: string, deck_json?: string | null);
    rewind_to(action_count: number, include_cards: boolean): string;
    state_json(include_cards: boolean): string;
    to_replay_json(): string;
    validate_invariants_json(): string;
}

export function wasm_apply_action(state_json: string, action_json: string): string;

export function wasm_canonicalize_replay_json(raw_json: string): string;

export function wasm_choose_ai_action(state_json: string, difficulty: string, rng_seed: string, alphazero_sims: number): string;

export function wasm_compute_power_value_delta(cards_json: string, config_json: string): number;

export function wasm_compute_power_value_totals(cards_json: string, config_json: string): string;

export function wasm_compute_spec_hash(spec_json: string): string;

export function wasm_create_game(options_json: string): string;

export function wasm_generate_deck(spec_json: string): string;

export function wasm_get_all_board_tiles(board_json: string, cards_json: string): string;

export function wasm_get_card_tiles(placed_json: string, cards_json: string): string;

export function wasm_get_legal_actions(state_json: string, limit: number): string;

export function wasm_get_path_connected_neighbors(board_json: string, cards_json: string, key: string, playmat_radius: number, playmat_rim_mode?: string | null): string;

export function wasm_get_power_specs(): string;

export function wasm_get_stealth_shortcuts(board_json: string, cards_json: string, pos_json: string, stealth_mode_json: string | null | undefined, playmat_radius: number, playmat_rim_mode?: string | null): string;

export function wasm_has_alphazero_weights(): boolean;

export function wasm_has_model_slot(slot: string): boolean;

export function wasm_has_solo_model_slot(slot: string): boolean;

export function wasm_is_board_connectivity_valid(board_json: string, cards_json: string, touched_json: string, playmat_radius: number, playmat_rim_mode?: string | null): boolean;

export function wasm_last_solo_weight_load_error(): string | undefined;

export function wasm_last_weight_load_error(): string | undefined;

export function wasm_load_alphazero_weights(bytes: Uint8Array | number[]): void;

export function wasm_load_model_slot(slot: string, bytes: Uint8Array | number[]): void;

export function wasm_load_solo_model_slot(slot: string, bytes: Uint8Array | number[]): void;

export function wasm_run_simulation(options_json: string): string;

/**
 * Returns JSON metadata for all 8 playable solo presets (4 `v7` baselines + 4 `wave1` winners).
 */
export function wasm_solo_mode_presets_json(): string;

export function wasm_step_explorer(board_json: string, cards_json: string, explorer_json: string, playmat_radius: number, playmat_rim_mode?: string | null): string;

export function wasm_validate_invariants(state_json: string): string;

export function wasm_wire_replay_to_canonical_json(raw_json: string): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmgamesession_free: (a: number, b: number) => void;
    readonly __wbg_wasmsolosession_free: (a: number, b: number) => void;
    readonly wasm_apply_action: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_canonicalize_replay_json: (a: number, b: number) => [number, number, number, number];
    readonly wasm_choose_ai_action: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly wasm_compute_power_value_delta: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly wasm_compute_power_value_totals: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_compute_spec_hash: (a: number, b: number) => [number, number, number, number];
    readonly wasm_create_game: (a: number, b: number) => [number, number, number, number];
    readonly wasm_generate_deck: (a: number, b: number) => [number, number, number, number];
    readonly wasm_get_all_board_tiles: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_get_card_tiles: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_get_legal_actions: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasm_get_path_connected_neighbors: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number, number];
    readonly wasm_get_power_specs: () => [number, number, number, number];
    readonly wasm_get_stealth_shortcuts: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number, number, number];
    readonly wasm_has_alphazero_weights: () => number;
    readonly wasm_has_model_slot: (a: number, b: number) => number;
    readonly wasm_has_solo_model_slot: (a: number, b: number) => number;
    readonly wasm_is_board_connectivity_valid: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number];
    readonly wasm_last_solo_weight_load_error: () => [number, number];
    readonly wasm_last_weight_load_error: () => [number, number];
    readonly wasm_load_alphazero_weights: (a: number, b: number) => [number, number];
    readonly wasm_load_model_slot: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasm_load_solo_model_slot: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasm_run_simulation: (a: number, b: number) => [number, number, number, number];
    readonly wasm_solo_mode_presets_json: () => [number, number, number, number];
    readonly wasm_step_explorer: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number, number];
    readonly wasm_validate_invariants: (a: number, b: number) => [number, number, number, number];
    readonly wasm_wire_replay_to_canonical_json: (a: number, b: number) => [number, number, number, number];
    readonly wasmgamesession_action_count: (a: number) => number;
    readonly wasmgamesession_all_board_tiles_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmgamesession_apply_action_and_state_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasmgamesession_apply_action_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmgamesession_card_tiles_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmgamesession_choose_ai_action_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly wasmgamesession_events_json: (a: number) => [number, number, number, number];
    readonly wasmgamesession_from_replay_json: (a: number, b: number) => [number, number, number];
    readonly wasmgamesession_from_replay_with_options_json: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number];
    readonly wasmgamesession_is_board_connectivity_valid: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly wasmgamesession_is_game_over: (a: number) => number;
    readonly wasmgamesession_legal_actions_json: (a: number, b: number) => [number, number, number, number];
    readonly wasmgamesession_new: (a: number, b: number) => [number, number, number];
    readonly wasmgamesession_path_connected_neighbors_json: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly wasmgamesession_preview_action_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasmgamesession_preview_legal_actions_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasmgamesession_rewind_to: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmgamesession_state_json: (a: number, b: number) => [number, number, number, number];
    readonly wasmgamesession_stealth_shortcuts_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly wasmgamesession_step_explorer_json: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly wasmgamesession_to_replay_json: (a: number) => [number, number, number, number];
    readonly wasmgamesession_validate_invariants_json: (a: number) => [number, number, number, number];
    readonly wasmsolosession_action_count: (a: number) => number;
    readonly wasmsolosession_apply_action_and_state_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasmsolosession_apply_action_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmsolosession_choose_hint_action_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly wasmsolosession_events_json: (a: number) => [number, number, number, number];
    readonly wasmsolosession_from_replay_json: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly wasmsolosession_is_game_over: (a: number) => number;
    readonly wasmsolosession_legal_actions_json: (a: number, b: number) => [number, number, number, number];
    readonly wasmsolosession_new: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number];
    readonly wasmsolosession_rewind_to: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmsolosession_state_json: (a: number, b: number) => [number, number, number, number];
    readonly wasmsolosession_to_replay_json: (a: number) => [number, number, number, number];
    readonly wasmsolosession_validate_invariants_json: (a: number) => [number, number, number, number];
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
