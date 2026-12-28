import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import {
  generateCanonicalDeck,
  PLAYER_COLORS,
  resolveDeckConfig,
  type DeckGenerationConfig,
  type DeckGenerator,
} from './deck';
import type { ResolvedTheme } from './theme';
import type { Result } from './result';
import { CANONICAL_RULESET, createRuleset, getDefaultTargetPoints } from './ruleset';
import type {
  CardDef,
  EngineError,
  GameAction,
  GameState,
  PlayerConfig,
  RulesetConfig,
} from './types';

export type CreateGameOptions = {
  readonly seed?: string;
  readonly players?: readonly PlayerConfig[];
  readonly playerCount?: number;
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetConfig>;
  /** Optional pre-resolved deck (e.g., loaded from SQLite by seed + specHash). */
  readonly deck?: readonly CardDef[];
  /** Optional custom deck generation parameters (`maxDelta`, `spanValue`, `exitValue`). */
  readonly deckConfig?: Partial<DeckGenerationConfig>;
  /** Optional power subset (defaults to all 16 canonical powers). */
  readonly deckPowers?: readonly string[];
  /** Optional resolved theme whose content layer supplies role candidates. */
  readonly theme?: ResolvedTheme;
  /** Optional injectable DeckGenerator (e.g., backed by a DeckStore). */
  readonly deckGenerator?: DeckGenerator;
};

const defaultPlayers = (count: number): PlayerConfig[] =>
  Array.from({ length: count }, (_, i) => ({
    name: i === 0 ? 'You' : `AI ${i}`,
    control: i === 0 ? 'human' : 'medium',
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));

export const createGame = (options: CreateGameOptions = {}): GameState => {
  const seed = options.seed ?? 'labyrinth-life-1';
  const ruleset = options.ruleset ? createRuleset(options.ruleset) : CANONICAL_RULESET;
  const players = options.players ?? defaultPlayers(options.playerCount ?? 3);

  if (players.length < 2 || players.length > 6) {
    throw new Error(`Player count must be between 2 and 6 (received ${players.length})`);
  }

  const targetPoints = options.targetPoints ?? getDefaultTargetPoints(players.length, ruleset);
  const deckOptions =
    options.deckPowers || options.theme
      ? { powers: options.deckPowers, theme: options.theme }
      : undefined;
  const deck =
    options.deck ??
    (options.deckGenerator
      ? options.deckGenerator.getOrCreateDeck(seed, options.deckConfig, deckOptions).cards
      : generateCanonicalDeck(seed, options.deckConfig, deckOptions).cards);

  const raw = ensureWasmReady().wasm_create_game(
    JSON.stringify({
      seed,
      players,
      targetPoints,
      ruleset,
      deck,
      deckConfig: options.deckConfig ? resolveDeckConfig(options.deckConfig) : null,
    }),
  );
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
