import { ensureWasmReady } from '#wasm-runtime';
import { buildCreateGameRequestJson, type CreateGameOptions } from './createGameRequest';
import type { Result } from './result';
import type { EngineError, GameAction, GameState, RulesetConfig } from './types';
import { parseWasmJson } from './wasmJson';

export type { CreateGameOptions } from './createGameRequest';

export const createGame = (options: CreateGameOptions = {}): GameState => {
  const raw = ensureWasmReady().wasm_create_game(buildCreateGameRequestJson(options));
  return parseWasmJson<GameState>(raw);
};

export const getActingPlayerIndex = (state: GameState): number => {
  switch (state.phase.kind) {
    case 'setup-goal':
    case 'setup-place':
    case 'setup-explorer':
      return state.phase.playerIndex;
    case 'move':
      return state.phase.move.controllerPlayerId;
    case 'choose-void-goal':
    case 'select-swapped-goal':
      return state.phase.playerId;
    case 'choose-turn-order':
    case 'play-card':
    case 'choose-power':
    case 'resolve-power':
    case 'trim-hand':
    case 'draft-market':
      return state.activePlayerIndex;
    case 'draw-exhausted':
      return state.phase.deciderPlayerId;
    case 'game-over':
      return -1;
    default: {
      const exhaustive: never = state.phase;
      return exhaustive;
    }
  }
};

export const getLegalActions = (state: GameState, limit?: number): GameAction[] => {
  const cap = limit === undefined || !Number.isFinite(limit) ? 0 : Math.max(1, Math.floor(limit));
  const raw = ensureWasmReady().wasm_get_legal_actions(JSON.stringify(state), cap);
  return parseWasmJson<GameAction[]>(raw);
};

export const applyAction = (
  state: GameState,
  action: GameAction,
): Result<GameState, EngineError> => {
  const raw = ensureWasmReady().wasm_apply_action(JSON.stringify(state), JSON.stringify(action));
  return parseWasmJson<Result<GameState, EngineError>>(raw);
};

export const validateStateInvariants = (state: GameState): string[] => {
  const raw = ensureWasmReady().wasm_validate_invariants(JSON.stringify(state));
  return parseWasmJson<string[]>(raw);
};

export type WireGameReplayInput = {
  readonly rulesetSchemaVersion: number;
  readonly seed: string;
  readonly playerCount: number;
  readonly targetPoints: number;
  readonly ruleset: RulesetConfig;
  readonly actions: readonly GameAction[];
};

export type CanonicalizedReplay = {
  readonly id: string;
  readonly seed: string;
  readonly rulesetSchemaVersion: number;
  readonly playerCount: number;
  readonly targetPoints: number;
  readonly actionCount: number;
  readonly canonicalJson: string;
};

export type CanonicalizeReplayResult =
  | { readonly ok: true; readonly value: CanonicalizedReplay }
  | { readonly ok: false; readonly status: 400 | 413 | 500; readonly error: string };

type WasmCanonicalizeReplayEnvelope =
  | { readonly ok: 'true'; readonly value: CanonicalizedReplay }
  | { readonly ok: 'false'; readonly status: 400 | 413 | 500; readonly error: string };

/**
 * Validates and converts a Playtest wire replay (`RulesetConfig` + `GameAction[]`) into
 * canonical `GameReplay<GameAction>` JSON compatible with `WasmGameSession.from_replay_json`,
 * `GameSession::replay_from`, and `lablife-worker` `POST /api/replays`.
 */
export const serializeCanonicalReplay = (input: WireGameReplayInput): string =>
  ensureWasmReady().wasm_wire_replay_to_canonical_json(JSON.stringify(input));

/**
 * Validates, normalizes (accepting nested `RulesetSpec` or flat camelCase `RulesetConfig`),
 * and computes the deterministic FNV-1a `rpl-...` ID and canonical JSON via Rust `lablife-core`,
 * returning a typed HTTP status on validation failure without catching unexpected WASM faults.
 */
export const tryCanonicalizeReplayJson = (rawJson: string): CanonicalizeReplayResult => {
  const raw = ensureWasmReady().wasm_canonicalize_replay_json(rawJson);
  const parsed = parseWasmJson<WasmCanonicalizeReplayEnvelope>(raw);
  return parsed.ok === 'true'
    ? { ok: true, value: parsed.value }
    : { ok: false, status: parsed.status, error: parsed.error };
};

/**
 * Throwing convenience wrapper around `tryCanonicalizeReplayJson` for tests and direct callers.
 */
export const canonicalizeReplayJson = (rawJson: string): CanonicalizedReplay => {
  const outcome = tryCanonicalizeReplayJson(rawJson);
  if (!outcome.ok) {
    throw new Error(outcome.error);
  }
  return outcome.value;
};
