import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import {
  PLAYER_COLORS,
  resolveDeckConfig,
  type DeckGenerationConfig,
  type DeckGenerator,
} from './deck';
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
  /** Optional pre-resolved 120-card deck (e.g., loaded from SQLite by seed). */
  readonly deck?: readonly CardDef[];
  /** Optional custom deck generation parameters (`maxDelta`, `spanValue`, `exitValue`). */
  readonly deckConfig?: Partial<DeckGenerationConfig>;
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
  const deck =
    options.deck ??
    (options.deckGenerator
      ? options.deckGenerator.getOrCreateDeck(seed, options.deckConfig).cards
      : undefined);

  const raw = ensureWasmReady().wasm_create_game(
    JSON.stringify({
      seed,
      players,
      targetPoints,
      ruleset,
      deck: deck ?? null,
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
    case 'play-card':
    case 'choose-power':
    case 'resolve-power':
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
