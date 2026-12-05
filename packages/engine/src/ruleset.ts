import * as v from 'valibot';
import { INFINITE_PLAYMAT_RADIUS } from './hex';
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
  stepsPerMove: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12)),
  gustoSteps: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12)),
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
  commandController: v.picklist(['active-player', 'target-player']),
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
  playmatRimMode: v.optional(v.picklist(['full18-loops', 'half9-loops', 'six-loops', 'no-loops'])),
  overdriveMode: v.optional(v.picklist(['none', 'bonus-match-point', 'lower-target-by-two'])),
  devianceMode: v.optional(v.picklist(['swap-cards', 'sanctuary'])),
  knowHowMode: v.optional(v.picklist(['remove-only', 'remove-and-draw', 'sanctuary'])),
  luckMode: v.optional(v.picklist(['discard-and-draw', 'draw-keep-best', 'draw-keep-top-discard'])),
  commandMode: v.optional(v.picklist(['canonical', 'positional-only', 'consolation-draw'])),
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
});

export const CANONICAL_RULESET: RulesetConfig = {
  id: 'canonical',
  name: 'Canonical',
  description:
    'Updated canonical Labyrinth Life rules: score floor 0, non-repeating power chains, unlimited GREED, reshuffle discard then Sudden Death on exhaustion, deadlock = tie, replacement overflow, islands allowed.',
  stepsPerMove: 5,
  gustoSteps: 5,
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
  commandController: 'active-player',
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

export const RULESET_PRESETS: readonly RulesetConfig[] = [
  CANONICAL_RULESET,
  {
    ...CANONICAL_RULESET,
    id: 'infinite-playmat',
    name: 'Infinite Play Mat (37 Hexes)',
    description:
      '37-hex playmat with 18 smooth rim U-turn loops (6 bold power colors × 3), 6 open corner voids, and card replacement to discard.',
    infinitePlaymat: true,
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
    id: 'nerf-gusto-command-4',
    name: 'Gusto & Command = 4 Steps',
    description: 'Dials back GUSTO and COMMAND from 5 tiles to 4 tiles to test power parity.',
    gustoSteps: 4,
    commandSteps: 4,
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
  {
    ...CANONICAL_RULESET,
    id: 'classic-upgraded',
    name: '★ Classic Upgraded (+3/-1 · Adj · Sanctuary)',
    description:
      'Stage 1–3 #1 overall (94.2 avg, 0% SD): Classic Move-then-Play with +3/-1 scoring (T=10/9), adjacent-only board mutation, and Sanctuary (Self or Perimeter shield) replacing Know-How.',
    matchPoints: 3,
    mismatchPoints: -1,
    targetPointsByPlayerCount: { 2: 10, 3: 9, 4: 9, 5: 9, 6: 9 },
    boardModifyScope: 'adjacent-to-any-player',
    knowHowMode: 'sanctuary',
  },
  {
    ...CANONICAL_RULESET,
    id: 'tactical-choice-sanctuary',
    name: '★ Tactical Choice + Sanctuary (100/100 in 4P)',
    description:
      'Stage 3 4P champion (100.0/100, Ent 0.72): Choice Per Turn (Move or Play first) + +3/-1 scoring (T=15/12), adjacent-only board mutation, and Sanctuary replacing Deviance.',
    matchPoints: 3,
    mismatchPoints: -1,
    targetPointsByPlayerCount: { 2: 15, 3: 14, 4: 12, 5: 12, 6: 12 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'adjacent-to-any-player',
    devianceMode: 'sanctuary',
  },
  {
    ...CANONICAL_RULESET,
    id: 'power-rework-bundle',
    name: '★ Full Power Rework Bundle (0% SD)',
    description:
      'All 4 winning Stage-3 power reworks together: Sanctuary (for Deviance), Know-How (Remove + Draw 1), Luck (Draw 3, Keep Best 3), Command (Positional-Only), Choice Per Turn, Adjacent-Only, +3/-1.',
    matchPoints: 3,
    mismatchPoints: -1,
    targetPointsByPlayerCount: { 2: 15, 3: 14, 4: 14, 5: 12, 6: 12 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'adjacent-to-any-player',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-and-draw',
    luckMode: 'draw-keep-best',
    commandMode: 'positional-only',
  },
  {
    ...CANONICAL_RULESET,
    id: 'playmat-9loop-rework',
    name: '★ Play Mat 9-Loop + Power Bundle (0% SD)',
    description:
      '37-hex Play Mat with 9 alternating rim loops (half density) + Choice Per Turn + Adjacent-Only + +3/-1 + all 4 Power Reworks (94.9 in 4P, 0% SD/draws).',
    infinitePlaymat: true,
    playmatRimMode: 'half9-loops',
    boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
    placementOverflowMode: 'replace-to-discard',
    matchPoints: 3,
    mismatchPoints: -1,
    targetPointsByPlayerCount: { 2: 14, 3: 12, 4: 12, 5: 12, 6: 12 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'adjacent-to-any-player',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-and-draw',
    luckMode: 'draw-keep-best',
    commandMode: 'positional-only',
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
