export const POWER_NAMES = [
  'deviance',
  'charm',
  'philosophy',
  'brawn',
  'logic',
  'creativity',
  'wit',
  'greed',
  'luck',
  'gusto',
  'know-how',
  'command',
  'stealth',
  'faith',
  'curiosity',
  'lust',
] as const;

export type PowerName = (typeof POWER_NAMES)[number];

export const TILE_TYPES = ['wall', 'loop', 'east', 'west', 'fork'] as const;
export type TileType = (typeof TILE_TYPES)[number];

export const EDGE_NAMES = ['nn', 'ne', 'se', 'ss', 'sw', 'nw'] as const;
export type EdgeName = (typeof EDGE_NAMES)[number];
export type EdgeIdx = 0 | 1 | 2 | 3 | 4 | 5;

export type Portal = 'outer' | 'ccw' | 'cw';
export type Facing = 'in' | 'out';

export type HexCoord = {
  readonly q: number;
  readonly r: number;
};

/** Canonical coordinate string `"q,r"`. */
export type CoordKey = `${number},${number}`;

/**
 * Exact address of one gray stepping-stone tile on a placed board card.
 * `worldEdge` is the world-oriented sector index (0=nn..5=nw).
 * `portal` identifies which of the sector's 2 or 3 gray tiles the explorer stands on.
 */
export type TilePos = {
  readonly cardKey: CoordKey;
  readonly worldEdge: EdgeIdx;
  readonly portal: Portal;
};

/**
 * Every gray stepping-stone tile has exactly two directional facings:
 * - `'out'`: pointing across this tile's `portal` boundary (outer card edge or adjacent sector)
 * - `'in'`: pointing inward toward the sector's internal divider or fork intersection
 */
export type ExplorerState = {
  readonly pos: TilePos;
  readonly facing: Facing;
};

export type PowerMeta = {
  readonly name: PowerName;
  readonly blurb: string;
  readonly description: string;
  readonly colorName: string;
  readonly hex: string;
  readonly oklch: readonly [number, number, number];
};

export type TileLoop = readonly [TileType, TileType, TileType, TileType, TileType, TileType];

export type CardDef = {
  readonly id: number;
  readonly roleName: string;
  readonly powers: readonly [PowerName, PowerName];
  /** Card-local tile types indexed 0..5 (nn, ne, se, ss, sw, nw) at rotation 0. */
  readonly tiles: TileLoop;
  /** Which power sits at vertices 0, 2, 4 (0 = powers[0], 1 = powers[1]). */
  readonly roleSpin: 0 | 1;
};

export type PlacedCard = {
  readonly cardId: number;
  readonly coord: HexCoord;
  /** Clockwise 60° steps (0..5). */
  readonly rotation: EdgeIdx;
  /** Cards buried beneath this top card when skyscraper mode stacks cards. */
  readonly underStack: readonly number[];
};

export type AiDifficulty = 'easy' | 'medium' | 'hard';
export type PlayerControl = 'human' | AiDifficulty;

export type PlayerConfig = {
  readonly name: string;
  readonly control: PlayerControl;
  readonly color: string;
};

export type PlayerState = {
  readonly id: number;
  readonly name: string;
  readonly control: PlayerControl;
  readonly color: string;
  readonly score: number;
  readonly goalCardId: number | null;
  readonly hand: readonly number[];
  readonly explorer: ExplorerState | null;
  /** Track turn number when player most recently reached their current score (for tie-breaks). */
  readonly lastScoreChangeTurn: number;
};

export type PowerSourceKey =
  | `played:${number}`
  | `faith:${number}`
  | `wit:${CoordKey}`
  | `lust:${number}`;

export type ActiveMoveContext = {
  /** Player whose explorer is moving. */
  readonly targetPlayerId: number;
  /** Player making intersection / reorientation choices. */
  readonly controllerPlayerId: number;
  readonly stepsRemaining: number;
  /** What phase to resume once movement finishes. */
  readonly afterMove: 'play-card' | 'finish-power' | 'end-turn';
};

export type PendingPowerContext = {
  readonly power: PowerName;
  /** Source card/origin key used for power-chain loop prevention. */
  readonly sourceKey: PowerSourceKey;
  /** Previously invoked power sources in the current chain. */
  readonly chainSources: readonly PowerSourceKey[];
  /** Previously invoked power names in the current chain. */
  readonly chainPowers: readonly PowerName[];
  /** Extra plays queued by GREED in this turn. */
  readonly greedDepth: number;
};

export type GamePhase =
  | { readonly kind: 'setup-goal'; readonly playerIndex: number }
  | { readonly kind: 'setup-place'; readonly playerIndex: number }
  | { readonly kind: 'setup-explorer'; readonly playerIndex: number }
  | { readonly kind: 'move'; readonly move: ActiveMoveContext }
  | {
      readonly kind: 'play-card';
      /** True when playing an extra card granted by GREED (turn ends without another draw). */
      readonly isGreedBonus: boolean;
      readonly greedDepth: number;
    }
  | {
      readonly kind: 'choose-power';
      readonly playedCardId: number;
      readonly isGreedBonus: boolean;
      readonly greedDepth: number;
    }
  | {
      readonly kind: 'resolve-power';
      readonly pending: PendingPowerContext;
      readonly isGreedBonus: boolean;
    }
  | {
      readonly kind: 'draw-exhausted';
      /** Leader who chooses between sudden-death and armageddon. */
      readonly deciderPlayerId: number;
      /** Resume point after resolving deck exhaustion. */
      readonly resume:
        | { readonly kind: 'end-turn' }
        | { readonly kind: 'greed-bonus'; readonly greedDepth: number }
        | {
            readonly kind: 'void-goal';
            readonly playerId: number;
            readonly move: ActiveMoveContext;
          }
        | { readonly kind: 'luck-draw'; readonly remaining: number; readonly isGreedBonus: boolean }
        | { readonly kind: 'philosophy-draw'; readonly isGreedBonus: boolean };
    }
  | { readonly kind: 'game-over'; readonly winnerIds: readonly number[]; readonly reason: string };

export type GameAction =
  | { readonly type: 'setup-goal'; readonly cardId: number }
  | {
      readonly type: 'setup-place';
      readonly cardId: number;
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
    }
  | { readonly type: 'setup-explorer'; readonly pos: TilePos; readonly facing: Facing }
  | { readonly type: 'step-move'; readonly branch?: Portal }
  | {
      readonly type: 'play-card';
      readonly cardId: number;
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
    }
  | { readonly type: 'choose-power'; readonly power: PowerName }
  | { readonly type: 'power-fizzle' }
  | { readonly type: 'power-curiosity'; readonly facing: Facing }
  | { readonly type: 'power-charm'; readonly targetPlayerId: number; readonly facing: Facing }
  | { readonly type: 'power-gusto' }
  | { readonly type: 'power-command'; readonly targetPlayerId: number }
  | {
      readonly type: 'power-stealth';
      readonly dest: TilePos;
      readonly facing: Facing;
    }
  | { readonly type: 'power-logic'; readonly cardKey: CoordKey; readonly rotation: EdgeIdx }
  | {
      readonly type: 'power-brawn';
      readonly fromKey: CoordKey;
      readonly toCoord: HexCoord;
      readonly rotation: EdgeIdx;
    }
  | {
      readonly type: 'power-deviance';
      readonly keyA: CoordKey;
      readonly keyB: CoordKey;
      readonly rotationA: EdgeIdx;
      readonly rotationB: EdgeIdx;
    }
  | {
      readonly type: 'power-creativity';
      readonly handCardId: number;
      readonly targetKey: CoordKey;
      readonly rotation: EdgeIdx;
    }
  | { readonly type: 'power-know-how'; readonly cardKey: CoordKey }
  | { readonly type: 'power-luck' }
  | { readonly type: 'power-philosophy'; readonly newGoalCardId: number }
  | { readonly type: 'power-faith'; readonly power: PowerName }
  | { readonly type: 'power-wit'; readonly power: PowerName }
  | { readonly type: 'power-greed' }
  | { readonly type: 'power-lust'; readonly handCardId: number; readonly power: PowerName }
  | { readonly type: 'choose-exhaustion'; readonly mode: 'sudden-death' | 'armageddon' };

export type GameEvent = {
  readonly seq: number;
  readonly turn: number;
  readonly playerId: number;
  readonly kind: string;
  readonly summary: string;
  readonly power?: PowerName;
  readonly fizzled?: boolean;
  readonly pointsDelta?: number;
};

export type EngineError = {
  readonly code:
    | 'INVALID_PHASE'
    | 'INVALID_ACTION'
    | 'ILLEGAL_PLACEMENT'
    | 'ILLEGAL_TARGET'
    | 'GAME_OVER';
  readonly message: string;
};

export type RulesetConfig = {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly stepsPerMove: number;
  readonly gustoSteps: number;
  readonly commandSteps: number;
  readonly matchPoints: number;
  readonly mismatchPoints: number;
  readonly deadEndPenalty: number;
  readonly allowNegativeScores: boolean;
  readonly initialHandSize: number;
  readonly targetPointsByPlayerCount: Readonly<Record<number, number>>;
  /**
   * How maze connectivity is enforced when placing or modifying cards:
   * - `'touched-only'`: canonical wording ("all cards touched by the effect must connect to at least one other card's path")
   * - `'all-cards'`: no card anywhere on the board may be left isolated (0 path connections)
   * - `'single-component'`: the entire maze must remain one connected path component
   */
  readonly connectivityMode: 'touched-only' | 'all-cards' | 'single-component';
  /** Whether CURIOSITY / CHARM must flip facing instead of allowing a no-op same facing. */
  readonly reorientMustFlip: boolean;
  /**
   * Guard against infinite FAITH / WIT / LUST chains:
   * - `'no-repeat-source'`: a chain cannot re-invoke the same card/source twice (prevents self-loops cleanly)
   * - `'no-repeat-power'`: a chain cannot use the same power name twice
   * - `'max-depth'`: cap chain length at `maxChainDepth`
   */
  readonly powerChainMode: 'no-repeat-source' | 'no-repeat-power' | 'max-depth';
  readonly maxChainDepth: number;
  /** Who chooses intersections and dead-end/void reorientations during COMMAND. */
  readonly commandController: 'active-player' | 'target-player';
  /** Whether reaching targetPoints during someone else's COMMAND immediately wins the game. */
  readonly commandCanWinOnOtherTurn: boolean;
  /** Whether STEALTH scores every card crossed through white space or only the landing card. */
  readonly stealthScoring: 'all-entered' | 'destination-only';
  /** What happens when an explorer hits the void during sudden death (draw pile empty). */
  readonly voidOnEmptyDeck: 'keep-goal' | 'draw-discard' | 'no-goal';
  /** Maximum GREED bonus plays in a single turn (prevents unbounded turn hogging). */
  readonly greedChainLimit: number;
  /** Optional board radius cap (e.g. 2 or 3) to test skyscraper stacking mode. */
  readonly boardRadiusLimit: number | null;
  /** Optional list of disabled powers (forced to fizzle) for A/B balance experiments. */
  readonly disabledPowers: readonly PowerName[];
};

export type GameState = {
  readonly seed: string;
  readonly rngState: number;
  readonly ruleset: RulesetConfig;
  readonly targetPoints: number;
  readonly cardsById: Readonly<Record<number, CardDef>>;
  readonly drawPile: readonly number[];
  readonly discardPile: readonly number[];
  readonly board: Readonly<Record<CoordKey, PlacedCard>>;
  readonly players: readonly PlayerState[];
  readonly activePlayerIndex: number;
  readonly turn: number;
  readonly suddenDeath: boolean;
  readonly phase: GamePhase;
  readonly events: readonly GameEvent[];
};
