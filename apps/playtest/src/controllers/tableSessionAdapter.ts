import type { RulesetSpec } from '@lablife/contract';
import {
  GameSessionClient,
  type AiDifficulty,
  type CardDef,
  type CoordKey,
  type CreateGameOptions,
  type EngineError,
  type ExplorerState,
  type Facing,
  type GameAction,
  type GameEvent,
  type GameState,
  type PlacedCard,
  type PlayerState,
  type Result,
  type StealthDestination,
  type StealthMode,
  type StealthShortcutOptions,
  type StepOutcome,
  type TilePos,
} from '@lablife/engine';

export type TableSessionKind = 'multiplayer' | 'solo';

/**
 * Narrow card presentation contract consumed by tabletop UI components.
 * Satisfied by both multiplayer `CardDef` and future solo card views.
 */
export type TableCardView = Pick<
  CardDef,
  'id' | 'powers' | 'roleName' | 'rolePrintName' | 'tiles' | 'roleSpin'
>;

/**
 * Narrow turn-log event contract consumed by `HistoryDrawer`.
 */
type TableEventView = Pick<GameEvent, 'seq' | 'turn' | 'summary' | 'fizzled'>;

/**
 * Narrow history/replay snapshot contract consumed by `HistoryDrawer`.
 */
export type TableHistoryViewState = {
  readonly rulesetName: string;
  readonly turn: number;
  readonly events: readonly TableEventView[];
};

/**
 * Narrow player hand & goal contract consumed by `FloatingHandDock`.
 */
export type TableHandPlayerView = Pick<PlayerState, 'id' | 'name' | 'hand' | 'goalCardId'>;

/**
 * Narrow player token/shield contract consumed by `HexBoard` and shield visuals.
 */
type TableBoardPlayerView = Pick<
  PlayerState,
  | 'id'
  | 'name'
  | 'color'
  | 'explorer'
  | 'perimeterShieldUntilTurn'
  | 'perimeterShieldCoord'
  | 'shieldedCardId'
  | 'cardShieldUntilTurn'
  | 'sabotageImmuneUntilTurn'
>;

/**
 * Explicit active mover descriptor (used when a solo entity such as a partner,
 * hunter, rival, or patron moves instead of a player entry in `state.players`).
 */
export interface ActiveMoverDescriptor {
  readonly playerId: number | null;
  readonly entityId?: string;
  readonly pos: TilePos;
  readonly facing: Facing;
  readonly color: string;
}

/**
 * Narrow board state contract consumed by `HexBoard` and `computeShieldVisuals`.
 * Keeps board rendering independent of multiplayer-only fields (hands, draw piles, scores).
 */
export type TableBoardViewState = {
  readonly board: Readonly<Record<CoordKey, PlacedCard>>;
  readonly cardsById: Readonly<Record<number, TableCardView>>;
  readonly players: readonly TableBoardPlayerView[];
  readonly activePlayerIndex: number;
  readonly activeMover?: ActiveMoverDescriptor | null;
  readonly ruleset: RulesetSpec;
  readonly phase:
    | { readonly kind: 'setup-explorer'; readonly playerIndex: number }
    | { readonly kind: 'move'; readonly move: { readonly targetPlayerId: number } }
    | { readonly kind: Exclude<string, 'setup-explorer' | 'move'> };
  readonly turn: number;
};

/**
 * Projects a full engine state into the minimal shape needed by `HistoryDrawer`.
 */
export const toHistoryViewState = (
  state: Pick<GameState, 'ruleset' | 'turn' | 'events'>,
): TableHistoryViewState => ({
  rulesetName: `v13 · ${state.ruleset.board === 'pm18' ? 'Playmat 18' : 'Open Table'}`,
  turn: state.turn,
  events: state.events,
});

/**
 * Projects a player state into the minimal shape needed by `FloatingHandDock`.
 */
export const toHandPlayerView = (
  player: Pick<PlayerState, 'id' | 'name' | 'hand' | 'goalCardId'>,
): TableHandPlayerView => ({
  id: player.id,
  name: player.name,
  hand: player.hand,
  goalCardId: player.goalCardId,
});

/**
 * Phase 2B seam decoupling Playtest session & staging controllers from concrete
 * multiplayer `GameSessionClient`, so future Sans-I/O `SoloSession` (`1P Solo`)
 * drops cleanly behind the same interface.
 */
export interface TableSessionAdapter<
  TState = GameState,
  TAction = GameAction,
  TError = EngineError,
> {
  readonly kind: TableSessionKind;
  readonly isDisposed: boolean;
  getState(): TState;
  legalActions(maxActions?: number): TAction[];
  applyAction(action: TAction): Result<TState, TError>;
  previewAction(action: TAction): Result<TState, TError>;
  previewLegalActions(action: TAction, maxActions?: number): TAction[];
  rewindTo(actionCount: number): TState;
  actionCount(): number;
  toReplayJson(): string;
  chooseAiAction(
    difficulty: AiDifficulty,
    rngSeed: string,
    alphazeroSims?: number,
    modelSlot?: string,
  ): TAction;
  stepExplorer(
    explorer: ExplorerState,
    boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
  ): StepOutcome;
  getStealthShortcuts(
    startPos: TilePos,
    options?: {
      readonly stealthMode?: StealthMode;
      readonly boardOverride?: Readonly<Record<CoordKey, PlacedCard>>;
    },
  ): StealthDestination[];
  getAllBoardTiles(boardOverride?: Readonly<Record<CoordKey, PlacedCard>>): TilePos[];
  dispose(): void;
}

/**
 * Multiplayer (`2P–6P`) adapter wrapping `@lablife/engine`'s `GameSessionClient`.
 */
export class MpTableSessionAdapter implements TableSessionAdapter {
  readonly kind: TableSessionKind = 'multiplayer';
  private readonly client: GameSessionClient;

  constructor(client: GameSessionClient) {
    this.client = client;
  }

  static create(options: CreateGameOptions = {}): MpTableSessionAdapter {
    return new MpTableSessionAdapter(GameSessionClient.create(options));
  }

  get isDisposed(): boolean {
    return this.client.isDisposed;
  }

  getState(): GameState {
    return this.client.getState();
  }

  legalActions(maxActions?: number): GameAction[] {
    return this.client.legalActions(maxActions);
  }

  applyAction(action: GameAction): Result<GameState, EngineError> {
    return this.client.applyAction(action);
  }

  previewAction(action: GameAction): Result<GameState, EngineError> {
    return this.client.previewAction(action);
  }

  previewLegalActions(action: GameAction, maxActions?: number): GameAction[] {
    return this.client.previewLegalActions(action, maxActions);
  }

  rewindTo(actionCount: number): GameState {
    return this.client.rewindTo(actionCount);
  }

  actionCount(): number {
    return this.client.actionCount();
  }

  toReplayJson(): string {
    return this.client.toReplayJson();
  }

  chooseAiAction(
    difficulty: AiDifficulty,
    rngSeed: string,
    alphazeroSims = 0,
    modelSlot?: string,
  ): GameAction {
    return this.client.chooseAiAction(difficulty, rngSeed, alphazeroSims, modelSlot);
  }

  stepExplorer(
    explorer: ExplorerState,
    boardOverride?: Readonly<Record<CoordKey, PlacedCard>>,
  ): StepOutcome {
    return this.client.stepExplorer(explorer, boardOverride);
  }

  getStealthShortcuts(
    startPos: TilePos,
    options?: StealthShortcutOptions & {
      readonly boardOverride?: Readonly<Record<CoordKey, PlacedCard>>;
    },
  ): StealthDestination[] {
    return this.client.getStealthShortcuts(startPos, options);
  }

  getAllBoardTiles(boardOverride?: Readonly<Record<CoordKey, PlacedCard>>): TilePos[] {
    return this.client.getAllBoardTiles(boardOverride);
  }

  dispose(): void {
    this.client.dispose();
  }
}
