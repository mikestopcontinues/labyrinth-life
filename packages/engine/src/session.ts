import { ensureWasmReady } from '#wasm-runtime';
import { buildCreateGameRequestJson, type CreateGameOptions } from './createGameRequest';
import type { StealthDestination, StealthShortcutOptions, StepOutcome } from './graph';
import type { Result } from './result';
import type {
  AiDifficulty,
  CardDef,
  CoordKey,
  EngineError,
  ExplorerState,
  GameAction,
  GameState,
  PlacedCard,
  PlayerConfig,
  RulesetConfig,
  TilePos,
} from './types';
import { parseWasmJson } from './wasmJson';

type WasmModule = ReturnType<typeof ensureWasmReady>;
type WasmGameSessionHandle = InstanceType<WasmModule['WasmGameSession']>;

const normalizeLimit = (limit?: number): number =>
  limit === undefined || !Number.isFinite(limit) ? 0 : Math.max(1, Math.floor(limit));

const serializeBoardOverride = (
  boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
): string | undefined => (boardOverride !== undefined ? JSON.stringify(boardOverride) : undefined);

/**
 * Stateful, zero-card-copy TypeScript facade over Rust `WasmGameSession`.
 *
 * Caches the immutable 120-card `cardsById` map once on first state read and merges it
 * onto every subsequent `include_cards = false` snapshot across moves, previews, and rewinds.
 */
export class GameSessionClient {
  private wasm: WasmGameSessionHandle | null;
  private canonicalCardsById: Readonly<Record<number, CardDef>> | null = null;

  private constructor(wasm: WasmGameSessionHandle) {
    this.wasm = wasm;
  }

  static create(options: CreateGameOptions = {}): GameSessionClient {
    const { WasmGameSession } = ensureWasmReady();
    const reqJson = buildCreateGameRequestJson(options);
    return new GameSessionClient(new WasmGameSession(reqJson));
  }

  /**
   * Reconstructs a `GameSessionClient` from canonical `GameReplay` JSON.
   * Note: bare `fromReplay(replayJson)` regenerates the canonical 16-power default deck from the
   * replay's `seed`; callers restoring a custom deck or non-default `deckConfig` must pass `deck`.
   */
  static fromReplay(
    replayJson: string,
    players?: readonly PlayerConfig[],
    deck?: readonly CardDef[],
  ): GameSessionClient {
    const { WasmGameSession } = ensureWasmReady();
    if (players === undefined && deck === undefined) {
      return new GameSessionClient(WasmGameSession.from_replay_json(replayJson));
    }
    return new GameSessionClient(
      WasmGameSession.from_replay_with_options_json(
        replayJson,
        players !== undefined ? JSON.stringify(players) : undefined,
        deck !== undefined ? JSON.stringify(deck) : undefined,
      ),
    );
  }

  get isDisposed(): boolean {
    return this.wasm === null;
  }

  private requireSession(): WasmGameSessionHandle {
    if (this.wasm === null) {
      throw new Error('GameSessionClient has been disposed.');
    }
    return this.wasm;
  }

  private hydrateState(raw: GameState, includedCards: boolean): GameState {
    if (includedCards) {
      this.canonicalCardsById = raw.cardsById;
      return raw;
    }
    return { ...raw, cardsById: this.canonicalCardsById! };
  }

  getState(): GameState {
    const wasm = this.requireSession();
    const includeCards = this.canonicalCardsById === null;
    const raw = parseWasmJson<GameState>(wasm.state_json(includeCards));
    return this.hydrateState(raw, includeCards);
  }

  legalActions(maxActions?: number): GameAction[] {
    const wasm = this.requireSession();
    return parseWasmJson<GameAction[]>(wasm.legal_actions_json(normalizeLimit(maxActions)));
  }

  applyAction(action: GameAction): Result<GameState, EngineError> {
    const wasm = this.requireSession();
    const includeCards = this.canonicalCardsById === null;
    const raw = wasm.apply_action_and_state_json(JSON.stringify(action), includeCards);
    const parsed = parseWasmJson<Result<GameState, EngineError>>(raw);
    if (!parsed.ok) return parsed;
    return { ok: true, value: this.hydrateState(parsed.value, includeCards) };
  }

  previewAction(action: GameAction): Result<GameState, EngineError> {
    const wasm = this.requireSession();
    const includeCards = this.canonicalCardsById === null;
    const raw = wasm.preview_action_json(JSON.stringify(action), includeCards);
    const parsed = parseWasmJson<Result<GameState, EngineError>>(raw);
    if (!parsed.ok) return parsed;
    return { ok: true, value: this.hydrateState(parsed.value, includeCards) };
  }

  previewLegalActions(action: GameAction, maxActions?: number): GameAction[] {
    const wasm = this.requireSession();
    const raw = wasm.preview_legal_actions_json(JSON.stringify(action), normalizeLimit(maxActions));
    return parseWasmJson<GameAction[]>(raw);
  }

  rewindTo(actionCount: number): GameState {
    const wasm = this.requireSession();
    if (!Number.isInteger(actionCount) || actionCount < 0) {
      throw new Error(`Invalid rewind actionCount: ${String(actionCount)}`);
    }
    const includeCards = this.canonicalCardsById === null;
    const raw = parseWasmJson<GameState>(wasm.rewind_to(actionCount, includeCards));
    return this.hydrateState(raw, includeCards);
  }

  actionCount(): number {
    return this.requireSession().action_count();
  }

  toReplayJson(): string {
    return this.requireSession().to_replay_json();
  }

  isGameOver(): boolean {
    return this.requireSession().is_game_over();
  }

  validateInvariants(): string[] {
    return parseWasmJson<string[]>(this.requireSession().validate_invariants_json());
  }

  chooseAiAction(
    difficulty: AiDifficulty,
    rngSeed: string,
    alphazeroSims = 0,
    modelSlot?: string,
  ): GameAction {
    const raw = this.requireSession().choose_ai_action_json(
      difficulty,
      rngSeed,
      alphazeroSims,
      modelSlot,
    );
    return parseWasmJson<GameAction>(raw);
  }

  stepExplorer(
    explorer: ExplorerState,
    boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
  ): StepOutcome {
    const raw = this.requireSession().step_explorer_json(
      JSON.stringify(explorer),
      serializeBoardOverride(boardOverride),
    );
    return parseWasmJson<StepOutcome>(raw);
  }

  getStealthShortcuts(
    startPos: TilePos,
    options?: StealthShortcutOptions & {
      readonly boardOverride?: Readonly<Record<CoordKey, PlacedCard>>;
    },
  ): StealthDestination[] {
    const raw = this.requireSession().stealth_shortcuts_json(
      JSON.stringify(startPos),
      options?.allowRevisitCard,
      serializeBoardOverride(options?.boardOverride),
    );
    return parseWasmJson<StealthDestination[]>(raw);
  }

  getAllBoardTiles(boardOverride?: Readonly<Record<CoordKey, PlacedCard>>): TilePos[] {
    const raw = this.requireSession().all_board_tiles_json(serializeBoardOverride(boardOverride));
    return parseWasmJson<TilePos[]>(raw);
  }

  getCardTiles(placed: PlacedCard): TilePos[] {
    const raw = this.requireSession().card_tiles_json(JSON.stringify(placed));
    return parseWasmJson<TilePos[]>(raw);
  }

  getPathConnectedNeighbors(
    key: CoordKey,
    boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
  ): CoordKey[] {
    const raw = this.requireSession().path_connected_neighbors_json(
      key,
      serializeBoardOverride(boardOverride),
    );
    return parseWasmJson<CoordKey[]>(raw);
  }

  isBoardConnectivityValid(
    touchedKeys: readonly CoordKey[],
    mode?: RulesetConfig['connectivityMode'],
    boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
  ): boolean {
    return this.requireSession().is_board_connectivity_valid(
      JSON.stringify(touchedKeys),
      mode !== undefined ? JSON.stringify(mode) : undefined,
      serializeBoardOverride(boardOverride),
    );
  }

  dispose(): void {
    this.canonicalCardsById = null;
    if (this.wasm !== null) {
      const handle = this.wasm;
      this.wasm = null;
      handle.free();
    }
  }
}
