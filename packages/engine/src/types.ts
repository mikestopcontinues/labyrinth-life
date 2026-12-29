import type {
  AvatarAbility,
  BoardModifyScope,
  Facing,
  HexCoord,
  PlaymatRimMode,
  Portal,
  Power,
  PowerSpec as ContractPowerSpec,
  PowerTone,
  SanctuaryMode,
  TileType,
  TurnOrderChoice,
  TurnOrderMode,
  WireActiveMoveContext,
  WireCardDef,
  WireEngineError,
  WireExhaustionModeChoice,
  WireExhaustionResume,
  WireExplorerState,
  WireGameAction,
  WireGameEvent,
  WireGamePhase,
  WireGameState,
  WirePendingPowerContext,
  WirePlacedCard,
  WirePlayerState,
  WireRulesetConfig,
  WireTilePos,
} from '@lablife/contract';

export type {
  AvatarAbility,
  BoardModifyScope,
  Facing,
  HexCoord,
  PlaymatRimMode,
  Portal,
  SanctuaryMode,
  TileType,
  TurnOrderChoice,
  TurnOrderMode,
};

type DeepReadonly<T> = T extends readonly (infer U)[]
  ? readonly DeepReadonly<U>[]
  : T extends object
    ? { readonly [K in keyof T]: DeepReadonly<T[K]> }
    : T;

type PartialBy<T, K extends keyof T> = Omit<T, K> & Partial<Pick<T, K>>;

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
] as const satisfies readonly Power[];

export type PowerName = Power;
export type ColorTone = PowerTone;

export const TILE_TYPES = [
  'wall',
  'loop',
  'east',
  'west',
  'fork',
] as const satisfies readonly TileType[];

export const EDGE_NAMES = ['nn', 'ne', 'se', 'ss', 'sw', 'nw'] as const;
export type EdgeName = (typeof EDGE_NAMES)[number];
export type EdgeIdx = 0 | 1 | 2 | 3 | 4 | 5;

/** Canonical coordinate string `"q,r"`. */
export type CoordKey = `${number},${number}`;

/**
 * Wire-format stepping-stone tile address (`{ cardKey, worldEdge, portal }`), narrowing
 * Rust-generated `WireTilePos` with branded `CoordKey` and `EdgeIdx`.
 */
export type TilePos = {
  readonly cardKey: CoordKey;
  readonly worldEdge: EdgeIdx;
  readonly portal: Portal;
};

export type ExplorerState = {
  readonly pos: TilePos;
  readonly facing: Facing;
};

export type PowerSpec = Omit<Readonly<ContractPowerSpec>, 'id'> & {
  readonly id: PowerName;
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

export type CardDef = Omit<DeepReadonly<WireCardDef>, 'powers' | 'roleSpin'> & {
  readonly powers: readonly [PowerName, PowerName];
  /** Which power sits at vertices 0, 2, 4 (0 = powers[0], 1 = powers[1]). */
  readonly roleSpin: 0 | 1;
};

export type PlacedCard = Omit<DeepReadonly<WirePlacedCard>, 'rotation'> & {
  /** Clockwise 60° steps (0..5). */
  readonly rotation: EdgeIdx;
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

export type PlayerConfig = {
  readonly name: string;
  readonly control: PlayerControl;
  readonly color: string;
};

type OptionalPlayerStateKeys =
  | 'avatarAbility'
  | 'avatarCharges'
  | 'wardUntilTurn'
  | 'sabotageImmuneUntilTurn'
  | 'perimeterShieldCoord'
  | 'perimeterShieldUntilTurn'
  | 'perimeterProtectsInhabitants'
  | 'chaptersCompleted';

export type PlayerState = PartialBy<
  Omit<DeepReadonly<WirePlayerState>, 'control' | 'explorer' | 'perimeterShieldCoord'> & {
    readonly control: PlayerControl;
    readonly explorer: ExplorerState | null;
    readonly perimeterShieldCoord?: HexCoord | null;
  },
  OptionalPlayerStateKeys
>;

export type ActiveMoveContext = DeepReadonly<WireActiveMoveContext>;
export type PendingPowerContext = DeepReadonly<WirePendingPowerContext>;
export type ExhaustionResume = DeepReadonly<WireExhaustionResume>;
export type GamePhase = DeepReadonly<WireGamePhase>;
export type GameEvent = Readonly<WireGameEvent>;
export type EngineError = Readonly<WireEngineError>;

type NarrowWireAction<A> = A extends { type: 'setup-place' }
  ? Omit<DeepReadonly<A>, 'rotation'> & { readonly rotation: EdgeIdx }
  : A extends { type: 'setup-explorer' }
    ? Omit<DeepReadonly<A>, 'pos'> & { readonly pos: TilePos }
    : A extends { type: 'play-card' }
      ? Omit<DeepReadonly<A>, 'rotation'> & { readonly rotation: EdgeIdx }
      : A extends { type: 'power-stealth' }
        ? Omit<DeepReadonly<A>, 'dest'> & { readonly dest: TilePos }
        : A extends { type: 'power-logic' }
          ? Omit<DeepReadonly<A>, 'cardKey' | 'rotation'> & {
              readonly cardKey: CoordKey;
              readonly rotation: EdgeIdx;
            }
          : A extends { type: 'power-brawn' }
            ? Omit<DeepReadonly<A>, 'fromKey' | 'rotation'> & {
                readonly fromKey: CoordKey;
                readonly rotation: EdgeIdx;
              }
            : A extends { type: 'power-deviance' }
              ? Omit<DeepReadonly<A>, 'keyA' | 'keyB' | 'rotationA' | 'rotationB'> & {
                  readonly keyA: CoordKey;
                  readonly keyB: CoordKey;
                  readonly rotationA: EdgeIdx;
                  readonly rotationB: EdgeIdx;
                }
              : A extends { type: 'power-creativity' }
                ? Omit<DeepReadonly<A>, 'targetKey' | 'rotation'> & {
                    readonly targetKey: CoordKey;
                    readonly rotation: EdgeIdx;
                  }
                : A extends { type: 'power-know-how' }
                  ? Omit<DeepReadonly<A>, 'cardKey'> & { readonly cardKey: CoordKey }
                  : A extends { type: 'choose-exhaustion' }
                    ? {
                        readonly type: 'choose-exhaustion';
                        readonly mode: WireExhaustionModeChoice;
                      }
                    : DeepReadonly<A>;

export type GameAction = NarrowWireAction<WireGameAction>;

type OptionalRulesetKeys =
  | 'playmatRimMode'
  | 'overdriveMode'
  | 'devianceMode'
  | 'knowHowMode'
  | 'sanctuaryMode'
  | 'luckMode'
  | 'commandMode'
  | 'voidBehavior'
  | 'hazardMoveMode'
  | 'voidPoints'
  | 'luckDrawCount'
  | 'turnOrderMode'
  | 'boardModifyScope'
  | 'placementScope'
  | 'sabotageCooldownTurns'
  | 'avatarSinglePowerGoal'
  | 'avatarAbilityCharges'
  | 'optionalPower'
  | 'freshHexMode'
  | 'goalSwapMode'
  | 'greedReinvention'
  | 'chaptersMode'
  | 'sideHustleMode'
  | 'lastLapFinale'
  | 'midStridePlay'
  | 'marketMode'
  | 'creativityMode'
  | 'faithMode'
  | 'twoPlayerMode';

export type RulesetConfig = PartialBy<
  Omit<DeepReadonly<WireRulesetConfig>, 'targetPointsByPlayerCount' | 'disabledPowers'> & {
    readonly targetPointsByPlayerCount: Readonly<Record<number, number>>;
    readonly disabledPowers: readonly PowerName[];
  },
  OptionalRulesetKeys
>;

type OptionalGameStateKeys =
  | 'reshuffles'
  | 'turnMoved'
  | 'turnPlayedCard'
  | 'turnUsedAvatar'
  | 'pendingHandTrim'
  | 'bonusMoveSteps'
  | 'crossroadsCards'
  | 'marketCards'
  | 'marketBlindStreak'
  | 'pendingChapterPivots'
  | 'isTwinExplorers'
  | 'turnScoredCoords'
  | 'finalRoundTriggered'
  | 'sideHustleFollowup'
  | 'pausedMove'
  | 'deferredGreedDepth';

export type GameState = PartialBy<
  Omit<
    DeepReadonly<WireGameState>,
    | 'ruleset'
    | 'cardsById'
    | 'board'
    | 'players'
    | 'sideHustleFollowup'
    | 'pausedMove'
    | 'deferredGreedDepth'
  > & {
    readonly ruleset: RulesetConfig;
    readonly cardsById: Readonly<Record<number, CardDef>>;
    readonly board: Readonly<Record<CoordKey, PlacedCard>>;
    readonly players: readonly PlayerState[];
    readonly sideHustleFollowup?: readonly [number, PowerName, number] | null;
    readonly pausedMove?: ActiveMoveContext | null;
    readonly deferredGreedDepth?: number | null;
  },
  OptionalGameStateKeys
>;

// Compile-time structural parity checks against Rust-generated `lablife-wasm` wire DTOs.
type AssertAssignable<Sub, Super> = Sub extends Super ? true : never;
type _WireParityChecks = [
  AssertAssignable<TilePos, DeepReadonly<WireTilePos>>,
  AssertAssignable<ExplorerState, DeepReadonly<WireExplorerState>>,
  AssertAssignable<PlacedCard, DeepReadonly<WirePlacedCard>>,
  AssertAssignable<CardDef, DeepReadonly<WireCardDef>>,
  AssertAssignable<GameAction, DeepReadonly<WireGameAction>>,
  AssertAssignable<GamePhase, DeepReadonly<WireGamePhase>>,
  AssertAssignable<GameEvent, Readonly<WireGameEvent>>,
  AssertAssignable<EngineError, Readonly<WireEngineError>>,
];
export type WireParityVerified = _WireParityChecks;
