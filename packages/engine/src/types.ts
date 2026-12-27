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

export type ColorTone = 'bold' | 'pastel';

export type PowerSpec = {
  readonly id: PowerName;
  readonly blurb: string;
  readonly description: string;
};

export type PowerMeta = {
  readonly name: PowerName;
  readonly blurb: string;
  readonly description: string;
  readonly colorName: string;
  readonly hex: string;
  readonly oklch: readonly [number, number, number];
  readonly tone: ColorTone;
};

export type TileLoop = readonly [TileType, TileType, TileType, TileType, TileType, TileType];

export type CardDef = {
  readonly id: number;
  readonly roleId?: string;
  readonly roleName: string;
  readonly rolePrintName?: string;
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

export type AiDifficulty =
  | 'easy'
  | 'medium'
  | 'hard'
  | 'az-novice'
  | 'az-casual'
  | 'az-club'
  | 'az-expert'
  | 'az-master'
  | 'az-oracle';
export type PlayerControl = 'human' | AiDifficulty;

export type AvatarAbility = 'quick-step' | 'free-reorient' | 'cycle-hand' | 'ward';
export type TurnOrderMode = 'move-then-play' | 'play-then-move' | 'choice-per-turn';
export type TurnOrderChoice = 'move-first' | 'play-first';
export type BoardModifyScope = 'any-board' | 'adjacent-to-any-player' | 'adjacent-to-self';
export type SanctuaryMode =
  | 'self-or-perimeter'
  | 'self-and-perimeter'
  | 'perimeter-and-inhabitants'
  | 'self-only'
  | 'perimeter-only';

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
  readonly avatarAbility?: AvatarAbility;
  readonly avatarCharges?: number;
  readonly wardUntilTurn?: number;
  readonly sabotageImmuneUntilTurn?: number;
  readonly perimeterShieldCoord?: HexCoord | null;
  readonly perimeterShieldUntilTurn?: number;
  readonly perimeterProtectsInhabitants?: boolean;
  readonly chaptersCompleted?: number;
};

export type PowerSourceKey =
  | `played:${number}`
  | `faith:${number}`
  | `wit:${CoordKey}`
  | `lust:${number}`
  | `luck:${number}`;

export type ActiveMoveContext = {
  /** Player whose explorer is moving. */
  readonly targetPlayerId: number;
  /** Player making intersection / reorientation choices. */
  readonly controllerPlayerId: number;
  readonly stepsRemaining: number;
  /** What phase to resume once movement finishes. */
  readonly afterMove:
    | 'play-card'
    | 'choose-power'
    | 'finish-power'
    | 'finish-greed-power'
    | 'end-turn'
    | 'chapter-pivot-end-turn';
  readonly afterMoveCardId?: number;
  readonly afterMoveIsGreed?: boolean;
  readonly afterMoveGreedDepth?: number;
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
  | { readonly kind: 'choose-turn-order' }
  | { readonly kind: 'move'; readonly move: ActiveMoveContext }
  | {
      readonly kind: 'choose-void-goal';
      readonly playerId: number;
      readonly move: ActiveMoveContext;
    }
  | {
      readonly kind: 'select-swapped-goal';
      readonly playerId: number;
      readonly candidateCardIds: readonly number[];
      readonly sourceKind: 'crossroads' | 'drawn';
      readonly move: ActiveMoveContext;
    }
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
      readonly luckChainSources?: readonly string[];
      readonly luckChainPowers?: readonly PowerName[];
    }
  | {
      readonly kind: 'resolve-power';
      readonly pending: PendingPowerContext;
      readonly isGreedBonus: boolean;
    }
  | {
      readonly kind: 'draft-market';
      readonly resume:
        | { readonly kind: 'end-turn' }
        | { readonly kind: 'after-play-move' }
        | { readonly kind: 'greed-bonus'; readonly greedDepth: number }
        | {
            readonly kind: 'void-goal';
            readonly playerId: number;
            readonly move: ActiveMoveContext;
          }
        | { readonly kind: 'luck-draw'; readonly remaining: number; readonly isGreedBonus: boolean }
        | { readonly kind: 'philosophy-draw'; readonly isGreedBonus: boolean };
    }
  | {
      readonly kind: 'trim-hand';
      readonly maxHand: number;
      readonly resume:
        | { readonly kind: 'end-turn' }
        | { readonly kind: 'after-play-move' }
        | { readonly kind: 'greed-bonus'; readonly greedDepth: number }
        | {
            readonly kind: 'void-goal';
            readonly playerId: number;
            readonly move: ActiveMoveContext;
          }
        | { readonly kind: 'luck-draw'; readonly remaining: number; readonly isGreedBonus: boolean }
        | { readonly kind: 'philosophy-draw'; readonly isGreedBonus: boolean };
    }
  | {
      readonly kind: 'draw-exhausted';
      /** Leader who chooses between sudden-death and armageddon. */
      readonly deciderPlayerId: number;
      /** Resume point after resolving deck exhaustion. */
      readonly resume:
        | { readonly kind: 'end-turn' }
        | { readonly kind: 'after-play-move' }
        | { readonly kind: 'greed-bonus'; readonly greedDepth: number }
        | {
            readonly kind: 'void-goal';
            readonly playerId: number;
            readonly move: ActiveMoveContext;
          }
        | { readonly kind: 'luck-draw'; readonly remaining: number; readonly isGreedBonus: boolean }
        | { readonly kind: 'philosophy-draw'; readonly isGreedBonus: boolean };
    }
  | {
      readonly kind: 'game-over';
      readonly winnerIds: readonly number[];
      readonly reason: string;
      readonly reasonKind?:
        | 'target-reached'
        | 'sudden-death-ended'
        | 'draw-exhausted'
        | 'deadlock-tie';
    };

export type GameAction =
  | { readonly type: 'setup-goal'; readonly cardId: number }
  | {
      readonly type: 'setup-place';
      readonly cardId: number;
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
    }
  | { readonly type: 'setup-explorer'; readonly pos: TilePos; readonly facing: Facing }
  | { readonly type: 'choose-turn-order'; readonly order: TurnOrderChoice }
  | { readonly type: 'use-avatar-ability' }
  | { readonly type: 'step-move'; readonly branch?: Portal }
  | { readonly type: 'choose-void-goal'; readonly swapGoal: boolean }
  | { readonly type: 'select-swapped-goal'; readonly cardId: number }
  | {
      readonly type: 'play-card';
      readonly cardId: number;
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
    }
  | { readonly type: 'choose-power'; readonly power: PowerName }
  | { readonly type: 'decline-power' }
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
  | {
      readonly type: 'power-creativity-market';
      readonly handCardId: number;
      readonly marketCardId: number;
    }
  | { readonly type: 'power-know-how'; readonly cardKey: CoordKey }
  | { readonly type: 'power-sanctuary'; readonly protectPerimeter: boolean }
  | { readonly type: 'power-luck' }
  | { readonly type: 'power-philosophy'; readonly newGoalCardId: number }
  | { readonly type: 'power-faith'; readonly power: PowerName }
  | { readonly type: 'power-wit'; readonly power: PowerName }
  | { readonly type: 'power-greed' }
  | { readonly type: 'power-lust'; readonly handCardId: number; readonly power: PowerName }
  | { readonly type: 'discard-hand-card'; readonly cardId: number }
  | { readonly type: 'draft-market-card'; readonly cardId: number | null }
  | { readonly type: 'greed-reinvent-goal'; readonly cardId: number }
  | { readonly type: 'pause-move-to-play' }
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
    | 'INVALID_CONFIG'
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
   * - `'no-repeat-power'`: canonical — once a power is used in a chain, it vanishes from options later in that chain
   * - `'no-repeat-source'`: a chain cannot re-invoke the same card/source twice
   * - `'max-depth'`: cap chain length at `maxChainDepth`
   */
  readonly powerChainMode: 'no-repeat-source' | 'no-repeat-power' | 'max-depth';
  readonly maxChainDepth: number | null;
  /** Whether reaching targetPoints during someone else's COMMAND immediately wins the game. */
  readonly commandCanWinOnOtherTurn: boolean;
  /** Whether STEALTH scores every card crossed through white space or only the landing card. */
  readonly stealthScoring: 'all-entered' | 'destination-only';
  /** Whether a single STEALTH shortcut may cross through the same card more than once. */
  readonly stealthAllowRevisitCard: boolean;
  /**
   * How draw-pile exhaustion is handled:
   * - `'reshuffle-then-sudden-death'`: canonical — reshuffle discard pile when draw pile empties; if both draw and discard are empty, automatically enter Sudden Death (0% draws)
   * - `'reshuffle-discard'`: reshuffle discard pile into draw pile; draw if deck, discard, and all hands are empty
   * - `'no-reshuffle-draw'`: discards are permanent — play out hands when draw pile empties, then end in a draw
   * - `'sudden-death-only'`: discards are permanent — automatically invoke Sudden Death when draw pile empties
   * - `'armageddon-only'`: automatically invoke Armageddon (reclaim uninhabited board + discards) when draw pile empties
   * - `'sudden-death-or-armageddon'`: classic PDF special case where the leader picks Sudden Death or Armageddon
   */
  readonly deckExhaustionMode:
    | 'reshuffle-then-sudden-death'
    | 'reshuffle-discard'
    | 'no-reshuffle-draw'
    | 'sudden-death-only'
    | 'armageddon-only'
    | 'sudden-death-or-armageddon';
  /** What happens when an explorer hits the void while draw pile (and discard, if reshuffling) is empty. */
  readonly voidOnEmptyDeck: 'keep-goal' | 'draw-discard' | 'no-goal';
  /** Optional cap on GREED bonus plays in a single turn (`null` = unlimited). */
  readonly greedChainLimit: number | null;
  /** How a sealed-maze placement deadlock is resolved (`'draw-tie'` = canonical tie; `'fallback-place'` = allow reopening). */
  readonly deadlockMode: 'draw-tie' | 'fallback-place';
  /**
   * How placements behave once bounded play space has no connectable empty hex left:
   * - `'replace-to-discard'`: canonical — replace an uninhabited card and send the old card to the discard pile
   * - `'stack'`: classic skyscraper stacking (bury old card underneath)
   */
  readonly placementOverflowMode: 'replace-to-discard' | 'stack';
  /**
   * Enables the 37-hex (radius-3) Infinite Play Mat with 18 perimeter U-turn connector loops
   * and 6 corner dead-end caps, replacing uninhabited cards to the discard pile when full.
   */
  readonly infinitePlaymat: boolean;
  /** Rim loop density on the 37-hex Play Mat (`full18-loops`, `half9-loops`, `six-loops`). */
  readonly playmatRimMode?: 'full18-loops' | 'half9-loops' | 'six-loops';
  /** Endgame acceleration triggered on first deck reshuffle (`none`, `bonus-match-point`, `lower-target-by-two`). */
  readonly overdriveMode?: 'none' | 'bonus-match-point' | 'lower-target-by-two';
  readonly devianceMode?: 'swap-cards' | 'sanctuary';
  readonly knowHowMode?: 'remove-only' | 'remove-and-draw' | 'sanctuary';
  readonly sanctuaryMode?: SanctuaryMode;
  readonly luckMode?:
    | 'discard-and-draw'
    | 'draw2-keep3'
    | 'draw3-keep3'
    | 'top-deck-power'
    | 'sanctuary';
  readonly commandMode?: 'canonical' | 'positional-only' | 'hijack-score';
  readonly voidBehavior?: 'replace-goal' | 'keep-goal' | 'optional-swap';
  readonly hazardMoveMode?: 'stop-on-hazard' | 'ricochet' | 'ricochet-walls-stop-void';
  /** Optional board radius cap (e.g. 2 or 3) to test bounded / skyscraper play. */
  readonly boardRadiusLimit: number | null;
  /** Optional list of disabled powers (forced to fizzle) for A/B balance experiments. */
  readonly disabledPowers: readonly PowerName[];
  readonly voidPoints?: number;
  readonly luckDrawCount?: number;
  readonly turnOrderMode?: TurnOrderMode;
  readonly boardModifyScope?: BoardModifyScope;
  readonly placementScope?: BoardModifyScope;
  readonly sabotageCooldownTurns?: number;
  readonly avatarSinglePowerGoal?: boolean;
  readonly avatarAbilityCharges?: number;
  readonly optionalPower?: boolean;
  readonly freshHexMode?: 'off' | 'once-per-turn' | 'exclude-turn-start';
  readonly goalSwapMode?: 'blind-top' | 'draw2-pick1' | 'crossroads3';
  readonly greedReinvention?: boolean;
  readonly chaptersMode?: 'off' | 'midlife-50' | 'late-twist-66' | 'three-act-33-66';
  readonly sideHustleMode?: 'off' | 'luck-only' | 'know-how-only' | 'greed-only';
  readonly lastLapFinale?: boolean;
  readonly midStridePlay?: boolean;
  readonly marketMode?: 'blind-deck' | 'open2' | 'open3';
  readonly creativityMode?: 'board-only' | 'board-or-market';
  readonly faithMode?: 'own-goal-only' | 'table-goal-fallback';
  readonly twoPlayerMode?: 'standard' | 'twin-explorers-min' | 'twin-explorers-sum';
};

export type GameState = {
  readonly seed: string;
  readonly rngState: number;
  readonly ruleset: RulesetConfig;
  readonly targetPoints: number;
  readonly cardsById: Readonly<Record<number, CardDef>>;
  readonly drawPile: readonly number[];
  readonly discardPile: readonly number[];
  readonly crossroadsCards?: readonly number[];
  readonly marketCards?: readonly number[];
  readonly marketBlindStreak?: number;
  readonly pendingChapterPivots?: number;
  readonly isTwinExplorers?: boolean;
  readonly finalRoundTriggered?: boolean;
  readonly sideHustleFollowup?: readonly [number, PowerName, number] | null;
  readonly pausedMove?: ActiveMoveContext | null;
  readonly deferredGreedDepth?: number | null;
  readonly board: Readonly<Record<CoordKey, PlacedCard>>;
  readonly players: readonly PlayerState[];
  readonly activePlayerIndex: number;
  readonly turn: number;
  readonly suddenDeath: boolean;
  readonly reshuffles?: number;
  readonly turnMoved?: boolean;
  readonly turnPlayedCard?: boolean;
  readonly turnUsedAvatar?: boolean;
  readonly bonusMoveSteps?: number;
  readonly pendingHandTrim?: boolean;
  readonly turnScoredCoords?: readonly (readonly [number, HexCoord])[];
  readonly phase: GamePhase;
  readonly events: readonly GameEvent[];
};
