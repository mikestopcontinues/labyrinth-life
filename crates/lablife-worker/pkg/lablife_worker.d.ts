/* tslint:disable */
/* eslint-disable */

/**
 * Zero-double-encoding output for generated decks: `powers_json` and `cards_json` are serialized
 * once in Rust and spliced directly into `response_json` so JS never parses/re-stringifies cards.
 */
export class GeneratedDeckOutput {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    takeCardsJson(): string;
    takePowersJson(): string;
    takeResponseJson(): string;
    readonly exitValue: number;
    readonly maxDelta: number;
    readonly powerValueDelta: number;
    readonly seed: string;
    readonly spanValue: number;
    readonly specHash: string;
}

/**
 * Zero-double-encoding output for validated replays: returns `canonical_json` directly without
 * wrapping and escaping it inside an outer JSON envelope.
 */
export class ValidatedReplayOutput {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    takeCanonicalJson(): string;
    readonly actionCount: number;
    readonly id: string;
    readonly playerCount: number;
    readonly rulesetSchemaVersion: number;
    readonly seed: string;
}

/**
 * Incremental `lablife-rules` validator held by a live `GameRoom` Durable Object isolate.
 */
export class WasmRoomValidator {
    free(): void;
    [Symbol.dispose](): void;
    actingSeat(): number | undefined;
    commitStaged(): void;
    discardStaged(): void;
    legalActionsJson(limit: number): string;
    constructor(seed: string, max_players: number, target_points: number, ruleset_json: string, committed_actions_json: string);
    stageSubmitActionJson(room_id: string, seed: string, max_players: number, target_points: number, ruleset_json: string, seats_json: string, action_seq: bigint, event_json: string): string;
    readonly actionSeq: bigint;
}

export function apply_room_meta_event_json(room_id: string, seed: string, max_players: number, target_points: number, ruleset_json: string, seats_json: string, action_seq: bigint, event_json: string): string;

export function compute_canonical_spec_hash(seed_raw: string): string;

export function compute_deck_etag(seed_raw: string): string;

export function create_room_meta_json(room_id: string, seed_raw: string, max_players: number, target_points?: number | null, ruleset_json?: string | null): string;

export function default_deck_max_tries(): number;

export function generate_canonical_deck(seed_raw: string): GeneratedDeckOutput;

export function is_immutable_model_id(model_id: string): boolean;

export function list_models_json(): string;

export function replay_etag_wasm(replay_id: string): string;

export function resolve_model_entry_json(model_id: string): string;

/**
 * Stateless helper returning canonical legal `GameAction`s for a room's seed, ruleset, and
 * committed action log (used by clients and integration tests).
 */
export function room_legal_actions_json(seed: string, max_players: number, target_points: number | null | undefined, ruleset_json: string | null | undefined, committed_actions_json: string, limit: number): string;

export function validate_replay(raw_json: string): ValidatedReplayOutput;

export function validate_room_id_wasm(room_id: string): string;

export function worker_max_replay_bytes(): number;

export function worker_ruleset_schema_version(): number;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_generateddeckoutput_free: (a: number, b: number) => void;
    readonly __wbg_validatedreplayoutput_free: (a: number, b: number) => void;
    readonly __wbg_wasmroomvalidator_free: (a: number, b: number) => void;
    readonly apply_room_meta_event_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: bigint, l: number, m: number) => [number, number, number, number];
    readonly compute_canonical_spec_hash: (a: number, b: number) => [number, number, number, number];
    readonly compute_deck_etag: (a: number, b: number) => [number, number, number, number];
    readonly create_room_meta_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly default_deck_max_tries: () => number;
    readonly generate_canonical_deck: (a: number, b: number) => [number, number, number];
    readonly generateddeckoutput_exitValue: (a: number) => number;
    readonly generateddeckoutput_maxDelta: (a: number) => number;
    readonly generateddeckoutput_powerValueDelta: (a: number) => number;
    readonly generateddeckoutput_seed: (a: number) => [number, number];
    readonly generateddeckoutput_spanValue: (a: number) => number;
    readonly generateddeckoutput_specHash: (a: number) => [number, number];
    readonly generateddeckoutput_takeCardsJson: (a: number) => [number, number];
    readonly generateddeckoutput_takePowersJson: (a: number) => [number, number];
    readonly generateddeckoutput_takeResponseJson: (a: number) => [number, number];
    readonly is_immutable_model_id: (a: number, b: number) => number;
    readonly list_models_json: () => [number, number, number, number];
    readonly replay_etag_wasm: (a: number, b: number) => [number, number];
    readonly resolve_model_entry_json: (a: number, b: number) => [number, number, number, number];
    readonly room_legal_actions_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number, number];
    readonly validate_replay: (a: number, b: number) => [number, number, number];
    readonly validate_room_id_wasm: (a: number, b: number) => [number, number, number, number];
    readonly validatedreplayoutput_actionCount: (a: number) => number;
    readonly validatedreplayoutput_id: (a: number) => [number, number];
    readonly validatedreplayoutput_playerCount: (a: number) => number;
    readonly validatedreplayoutput_rulesetSchemaVersion: (a: number) => number;
    readonly validatedreplayoutput_seed: (a: number) => [number, number];
    readonly validatedreplayoutput_takeCanonicalJson: (a: number) => [number, number];
    readonly wasmroomvalidator_actingSeat: (a: number) => number;
    readonly wasmroomvalidator_actionSeq: (a: number) => bigint;
    readonly wasmroomvalidator_commitStaged: (a: number) => void;
    readonly wasmroomvalidator_discardStaged: (a: number) => void;
    readonly wasmroomvalidator_legalActionsJson: (a: number, b: number) => [number, number, number, number];
    readonly wasmroomvalidator_new: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number];
    readonly wasmroomvalidator_stageSubmitActionJson: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: bigint, m: number, n: number) => [number, number, number, number];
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
