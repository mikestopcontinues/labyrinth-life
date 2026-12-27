import * as v from 'valibot';
import { INFINITE_PLAYMAT_RADIUS, type PlaymatRimMode } from './hex';
import { POWER_NAMES, type RulesetConfig } from './types';

/**
 * Flat-7 canonical target points across 2P..6P: keeps turns/player balanced under
 * bash-the-leader play while keeping Sudden Death rates low and table footprint compact.
 */
export const CANONICAL_TARGET_POINTS: Readonly<Record<number, number>> = {
  2: 7,
  3: 7,
  4: 7,
  5: 7,
  6: 7,
};

export const PDF_CLASSIC_TARGET_POINTS: Readonly<Record<number, number>> = {
  2: 21,
  3: 18,
  4: 15,
  5: 12,
  6: 9,
};

export const rulesetSchema = v.object({
  id: v.string(),
  name: v.string(),
  description: v.string(),
  commandSteps: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12)),
  matchPoints: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(10)),
  mismatchPoints: v.pipe(v.number(), v.integer(), v.minValue(-5), v.maxValue(0)),
  deadEndPenalty: v.pipe(v.number(), v.integer(), v.minValue(-5), v.maxValue(0)),
  allowNegativeScores: v.boolean(),
  initialHandSize: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(7)),
  targetPointsByPlayerCount: v.record(v.string(), v.pipe(v.number(), v.integer(), v.minValue(1))),
  connectivityMode: v.picklist(['touched-only', 'all-cards', 'single-component']),
  reorientMustFlip: v.boolean(),
  powerChainMode: v.picklist(['no-repeat-source', 'no-repeat-power', 'max-depth']),
  maxChainDepth: v.nullable(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(20))),
  commandCanWinOnOtherTurn: v.boolean(),
  stealthScoring: v.picklist(['all-entered', 'destination-only']),
  stealthAllowRevisitCard: v.boolean(),
  deckExhaustionMode: v.picklist([
    'reshuffle-then-sudden-death',
    'reshuffle-discard',
    'no-reshuffle-draw',
    'sudden-death-only',
    'armageddon-only',
    'sudden-death-or-armageddon',
  ]),
  voidOnEmptyDeck: v.picklist(['keep-goal', 'draw-discard', 'no-goal']),
  greedChainLimit: v.nullable(v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(10))),
  deadlockMode: v.picklist(['draw-tie', 'fallback-place']),
  placementOverflowMode: v.picklist(['replace-to-discard', 'stack']),
  infinitePlaymat: v.boolean(),
  playmatRimMode: v.optional(v.picklist(['full18-loops', 'half9-loops', 'six-loops'])),
  overdriveMode: v.optional(v.picklist(['none', 'bonus-match-point', 'lower-target-by-two'])),
  devianceMode: v.optional(v.picklist(['swap-cards', 'sanctuary'])),
  knowHowMode: v.optional(v.picklist(['remove-only', 'remove-and-draw', 'sanctuary'])),
  sanctuaryMode: v.optional(
    v.picklist([
      'self-or-perimeter',
      'self-and-perimeter',
      'perimeter-and-inhabitants',
      'self-only',
      'perimeter-only',
    ]),
  ),
  luckMode: v.optional(
    v.picklist(['discard-and-draw', 'draw2-keep3', 'draw3-keep3', 'top-deck-power', 'sanctuary']),
  ),
  commandMode: v.optional(v.picklist(['canonical', 'positional-only', 'hijack-score'])),
  voidBehavior: v.optional(v.picklist(['replace-goal', 'keep-goal', 'optional-swap'])),
  hazardMoveMode: v.optional(
    v.picklist(['stop-on-hazard', 'ricochet', 'ricochet-walls-stop-void']),
  ),
  boardRadiusLimit: v.nullable(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(10))),
  disabledPowers: v.array(v.picklist(POWER_NAMES)),
  voidPoints: v.optional(v.pipe(v.number(), v.integer(), v.minValue(-5), v.maxValue(5))),
  luckDrawCount: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(7))),
  turnOrderMode: v.optional(v.picklist(['move-then-play', 'play-then-move', 'choice-per-turn'])),
  boardModifyScope: v.optional(
    v.picklist(['any-board', 'adjacent-to-any-player', 'adjacent-to-self']),
  ),
  placementScope: v.optional(
    v.picklist(['any-board', 'adjacent-to-any-player', 'adjacent-to-self']),
  ),
  sabotageCooldownTurns: v.optional(v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(5))),
  avatarSinglePowerGoal: v.optional(v.boolean()),
  avatarAbilityCharges: v.optional(v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(5))),
  optionalPower: v.optional(v.boolean()),
  freshHexMode: v.optional(v.picklist(['off', 'once-per-turn', 'exclude-turn-start'])),
  goalSwapMode: v.optional(v.picklist(['blind-top', 'draw2-pick1', 'crossroads3'])),
  greedReinvention: v.optional(v.boolean()),
  chaptersMode: v.optional(v.picklist(['off', 'midlife-50', 'late-twist-66', 'three-act-33-66'])),
  sideHustleMode: v.optional(v.picklist(['off', 'luck-only', 'know-how-only', 'greed-only'])),
  lastLapFinale: v.optional(v.boolean()),
  midStridePlay: v.optional(v.boolean()),
  marketMode: v.optional(v.picklist(['blind-deck', 'open2', 'open3'])),
  creativityMode: v.optional(v.picklist(['board-only', 'board-or-market'])),
  faithMode: v.optional(v.picklist(['own-goal-only', 'table-goal-fallback'])),
  twoPlayerMode: v.optional(v.picklist(['standard', 'twin-explorers-min', 'twin-explorers-sum'])),
});

export const CANONICAL_RULESET: RulesetConfig = {
  id: 'canonical',
  name: 'Canonical',
  description:
    'Updated canonical Labyrinth Life rules: score floor 0, non-repeating power chains, unlimited GREED, reshuffle discard then Sudden Death on exhaustion, deadlock = tie, replacement overflow, islands allowed.',
  commandSteps: 5,
  matchPoints: 2,
  mismatchPoints: -1,
  deadEndPenalty: -1,
  allowNegativeScores: false,
  initialHandSize: 5,
  targetPointsByPlayerCount: CANONICAL_TARGET_POINTS,
  connectivityMode: 'touched-only',
  reorientMustFlip: true,
  powerChainMode: 'no-repeat-power',
  maxChainDepth: null,
  commandCanWinOnOtherTurn: true,
  stealthScoring: 'all-entered',
  stealthAllowRevisitCard: true,
  deckExhaustionMode: 'reshuffle-then-sudden-death',
  voidOnEmptyDeck: 'keep-goal',
  greedChainLimit: null,
  deadlockMode: 'draw-tie',
  placementOverflowMode: 'replace-to-discard',
  infinitePlaymat: false,
  boardRadiusLimit: null,
  disabledPowers: [],
};

const V8_TARGET_LADDER: Readonly<Record<number, number>> = {
  2: 24,
  3: 20,
  4: 18,
  5: 16,
  6: 15,
};

const V8_BASE_KIT: RulesetConfig = {
  ...CANONICAL_RULESET,
  matchPoints: 3,
  mismatchPoints: 0,
  deadEndPenalty: -1,
  voidPoints: -1,
  commandSteps: 5,
  targetPointsByPlayerCount: V8_TARGET_LADDER,
  turnOrderMode: 'choice-per-turn',
  boardModifyScope: 'any-board',
  voidBehavior: 'optional-swap',
  hazardMoveMode: 'stop-on-hazard',
  commandMode: 'canonical',
};

export const CANONICAL_ONLINE_RULESET: RulesetConfig = {
  ...V8_BASE_KIT,
  id: 'v8-kit1-double-crown',
  name: 'Canonical (Kit 1 · Double-Crown)',
  description:
    'Present canonical Labyrinth Life rules: Choice-per-Turn, +3 match / 0 mismatch / −1 dead-end / −1 void, Optional Void Swap, Stop on Hazard, Luck Draw 3 Keep 3, Deviance → Sanctuary (7-card ring + inhabitants), Know-How Remove-Only, Command target picks forks, targets 24/20/18/16/15.',
  devianceMode: 'sanctuary',
  knowHowMode: 'remove-only',
  sanctuaryMode: 'perimeter-and-inhabitants',
  luckMode: 'draw3-keep3',
};

export const RULESET_PRESETS: readonly RulesetConfig[] = [
  CANONICAL_ONLINE_RULESET,
  {
    ...V8_BASE_KIT,
    id: 'v8-kit2-simpler-ring',
    name: '★ Kit 2 · Simpler Ring (Choice · Physical 0/−1/−1 · Stop · Perim-Only)',
    description:
      'v8 #2 Open (Joint5 90.09 · AI 5P 86.35 · BGG 7.793) & #1 PM18 Play Mat (Joint 89.34 · 0.0% SD): Identical to Kit 1 except Deviance→Sanctuary protects only the 7-card perimeter (no inhabitant shielding from Charm/Command) — simpler ring-only bookkeeping.',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-only',
    sanctuaryMode: 'perimeter-only',
    luckMode: 'draw3-keep3',
  },
  {
    ...V8_BASE_KIT,
    id: 'v8-kit3-max-bgg-open',
    name: '★ Kit 3 · Max BGG Open (Choice · Physical 0/−1/−1 · Stop · KH→Sanctuary)',
    description:
      'v8 Highest Open-Table BGG (Joint5 89.95 · AI 5P 85.47 · BGG 7.822 · Core 8.098 · Churn 1.02%): Identical to Kit 1 except Know-How→Sanctuary (Self+Perimeter) while keeping printed Deviance (Swap Cards). Best on Open Table (zero card-removal powers crowd bounded Play Mats).',
    knowHowMode: 'sanctuary',
    devianceMode: 'swap-cards',
    sanctuaryMode: 'self-and-perimeter',
    luckMode: 'draw3-keep3',
  },
  {
    ...V8_BASE_KIT,
    id: 'v8-kit4-purist-1edit',
    name: '★ Kit 4 · 1-Edit Purist (Choice · Physical 0/−1/−1 · Stop · Printed Luck)',
    description:
      'v8 Minimal-Card-Edit Foil (Joint5 89.44 Open / 90.23 at 24/19/17/16/15 · PM9 min 83.49 · 0.0% SD everywhere): Identical to Kit 1 except Luck stays printed Replace Hand (strict 3-card cap) — only 1 power replacement across all 16 cards and zero Draw-3-Keep-3 sift downtime.',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-only',
    sanctuaryMode: 'perimeter-and-inhabitants',
    luckMode: 'discard-and-draw',
  },
  {
    ...V8_BASE_KIT,
    id: 'v8-kit1-playmat-pm9',
    name: '★ Companion · Kit 1 on PM9 Play Mat (9 Alternating Rim Loops)',
    description:
      '37-hex Play Mat with 9 alternating rim U-turn loops + 15 open rim voids using 100% identical base rules & targets (24/20/18/16/15) to Kit 1 (v8 #1 Play Mat: Joint 89.56 · AI 84.74 · BGG 7.814 · 0.0% SD).',
    infinitePlaymat: true,
    playmatRimMode: 'half9-loops',
    boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
    placementOverflowMode: 'replace-to-discard',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-only',
    sanctuaryMode: 'perimeter-and-inhabitants',
    luckMode: 'draw3-keep3',
  },
  CANONICAL_RULESET,
  {
    ...CANONICAL_RULESET,
    id: 'infinite-playmat',
    name: 'Infinite Play Mat (37 Hexes · 18 Loops)',
    description:
      '37-hex playmat with 18 smooth rim U-turn loops (6 bold power colors × 3), 6 open corner voids, and card replacement to discard.',
    infinitePlaymat: true,
    playmatRimMode: 'full18-loops',
    boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
    placementOverflowMode: 'replace-to-discard',
  },
  {
    ...CANONICAL_RULESET,
    id: 'stealth-no-revisit',
    name: 'Stealth: No Card Revisits',
    description: 'Prevents crossing through the same card twice during a single STEALTH shortcut.',
    stealthAllowRevisitCard: false,
  },
  {
    ...CANONICAL_RULESET,
    id: 'all-cards-connected',
    name: 'No Isolated Cards',
    description:
      'KNOW-HOW, BRAWN, and LOGIC cannot leave any untouched neighbor card with zero path connections.',
    connectivityMode: 'all-cards',
  },
  {
    ...CANONICAL_RULESET,
    id: 'sudden-death-armageddon',
    name: 'PDF Classic: Sudden Death / Armageddon',
    description:
      'Uses the 3-page PDF draw-pile exhaustion choice (Sudden Death vs Armageddon) and 21/18/15/12/9 targets.',
    targetPointsByPlayerCount: PDF_CLASSIC_TARGET_POINTS,
    deckExhaustionMode: 'sudden-death-or-armageddon',
    voidOnEmptyDeck: 'draw-discard',
  },
  {
    ...CANONICAL_RULESET,
    id: 'nerf-command-3',
    name: 'Command = 3 Steps',
    description: 'Dials back COMMAND from 5 tiles to 3 tiles to test power parity.',
    commandSteps: 3,
  },
  {
    ...CANONICAL_RULESET,
    id: 'compact-replace',
    name: 'Compact Table (Radius 2 Replace)',
    description:
      'Caps open maze radius to 2 hex rings (19 hexes) so card-replacement overflow triggers early.',
    boardRadiusLimit: 2,
    placementOverflowMode: 'replace-to-discard',
  },
  {
    ...CANONICAL_RULESET,
    id: 'choice-turn-order',
    name: 'Choice Per Turn (Move or Play First)',
    description: 'Each turn, choose whether to Move-then-Play or Play-then-Move before acting.',
    turnOrderMode: 'choice-per-turn',
  },
  {
    ...CANONICAL_RULESET,
    id: 'adjacent-modify',
    name: 'Adjacent-Only Board Modify',
    description:
      'Board-mutating powers (Logic, Brawn, Deviance, Know-How, Creativity) may only target cards adjacent to an explorer.',
    boardModifyScope: 'adjacent-to-any-player',
  },
  {
    ...CANONICAL_RULESET,
    id: 'avatar-abilities',
    name: 'Avatar (1-Power Goal + 1-Time Ability)',
    description:
      'Goal cards score on their primary avatar power only, and each player gains a one-time Avatar active ability.',
    avatarSinglePowerGoal: true,
    avatarAbilityCharges: 1,
  },
  {
    ...CANONICAL_RULESET,
    id: 'sabotage-cooldown',
    name: 'Sabotage Cooldown (1 Round)',
    description:
      'Players targeted by direct sabotage (Charm, Command) gain 1 round of sabotage protection.',
    sabotageCooldownTurns: 1,
  },
];

export const getDefaultTargetPoints = (
  playerCount: number,
  ruleset: RulesetConfig = CANONICAL_RULESET,
): number => {
  return ruleset.targetPointsByPlayerCount[playerCount] ?? Math.max(7, 21 - playerCount * 2);
};

export const getEffectiveBoardRadius = (ruleset: RulesetConfig): number | null => {
  if (ruleset.infinitePlaymat) {
    return ruleset.boardRadiusLimit ?? INFINITE_PLAYMAT_RADIUS;
  }
  return ruleset.boardRadiusLimit;
};

export const getEffectivePlaymatRadius = (ruleset: RulesetConfig): number | null => {
  if (!ruleset.infinitePlaymat) return null;
  return ruleset.boardRadiusLimit ?? INFINITE_PLAYMAT_RADIUS;
};

export const getEffectivePlaymatRimMode = (ruleset: RulesetConfig): PlaymatRimMode =>
  ruleset.playmatRimMode ?? 'full18-loops';

export type RulesetCoherenceViolation = {
  readonly code:
    | 'MULTIPLE_SANCTUARY_SLOTS'
    | 'MARKET_AND_CROSSROADS_CONFLICT'
    | 'CREATIVITY_REQUIRES_OPEN_MARKET';
  readonly fields: readonly (keyof RulesetConfig)[];
  readonly message: string;
};

export type RulesetCoherenceResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly violations: readonly RulesetCoherenceViolation[] };

/**
 * Enforces the cross-field algebraic invariants from Rust `RulesetSpec::try_from_config`:
 * 1. At most one power slot (`devianceMode`, `knowHowMode`, `luckMode`) may be `'sanctuary'`.
 * 2. Open Market (`marketMode !== 'blind-deck'`) cannot be combined with `goalSwapMode: 'crossroads3'`.
 * 3. `creativityMode: 'board-or-market'` requires an Open Market (`marketMode !== 'blind-deck'`).
 */
export const validateRulesetCoherence = (
  ruleset: Partial<RulesetConfig>,
): RulesetCoherenceResult => {
  const violations: RulesetCoherenceViolation[] = [];

  const sanctuaryFields: (keyof RulesetConfig)[] = [];
  const sanctuaryNames: string[] = [];
  if (ruleset.devianceMode === 'sanctuary') {
    sanctuaryFields.push('devianceMode');
    sanctuaryNames.push('deviance');
  }
  if (ruleset.knowHowMode === 'sanctuary') {
    sanctuaryFields.push('knowHowMode');
    sanctuaryNames.push('know-how');
  }
  if (ruleset.luckMode === 'sanctuary') {
    sanctuaryFields.push('luckMode');
    sanctuaryNames.push('luck');
  }
  if (sanctuaryFields.length > 1) {
    violations.push({
      code: 'MULTIPLE_SANCTUARY_SLOTS',
      fields: sanctuaryFields,
      message: `At most one power may hold Sanctuary (conflicting slots: ${sanctuaryNames.join(' + ')}).`,
    });
  }

  const marketMode = ruleset.marketMode ?? 'blind-deck';
  const goalSwapMode = ruleset.goalSwapMode ?? 'blind-top';
  if (marketMode !== 'blind-deck' && goalSwapMode === 'crossroads3') {
    violations.push({
      code: 'MARKET_AND_CROSSROADS_CONFLICT',
      fields: ['marketMode', 'goalSwapMode'],
      message: 'Open Market (open2/open3) cannot be combined with Crossroads 3 goal swaps.',
    });
  }

  const creativityMode = ruleset.creativityMode ?? 'board-only';
  if (marketMode === 'blind-deck' && creativityMode === 'board-or-market') {
    violations.push({
      code: 'CREATIVITY_REQUIRES_OPEN_MARKET',
      fields: ['creativityMode', 'marketMode'],
      message: 'Creativity "board-or-market" requires an Open Market (open2 or open3).',
    });
  }

  return violations.length === 0 ? { ok: true } : { ok: false, violations };
};

export const createRuleset = (overrides: Partial<RulesetConfig> = {}): RulesetConfig => {
  const infinitePlaymat = overrides.infinitePlaymat ?? CANONICAL_RULESET.infinitePlaymat;
  const boardRadiusLimit =
    overrides.boardRadiusLimit !== undefined
      ? overrides.boardRadiusLimit
      : infinitePlaymat
        ? INFINITE_PLAYMAT_RADIUS
        : CANONICAL_RULESET.boardRadiusLimit;

  const merged: RulesetConfig = {
    ...CANONICAL_RULESET,
    ...overrides,
    infinitePlaymat,
    boardRadiusLimit,
    targetPointsByPlayerCount: {
      ...CANONICAL_RULESET.targetPointsByPlayerCount,
      ...overrides.targetPointsByPlayerCount,
    },
    disabledPowers: overrides.disabledPowers ?? CANONICAL_RULESET.disabledPowers,
  };
  v.parse(rulesetSchema, merged);
  return merged;
};
