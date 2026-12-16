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
  sanctuaryMode: v.optional(
    v.picklist([
      'self-or-perimeter',
      'self-and-perimeter',
      'perimeter-and-inhabitants',
      'self-only',
      'perimeter-only',
    ]),
  ),
  luckMode: v.optional(v.picklist(['discard-and-draw', 'draw2-keep3', 'draw3-keep3'])),
  commandMode: v.optional(v.picklist(['canonical', 'positional-only'])),
  voidBehavior: v.optional(v.picklist(['replace-goal', 'keep-goal', 'optional-swap'])),
  hazardMoveMode: v.optional(
    v.picklist(['stop-on-hazard', 'ricochet', 'ricochet-walls-stop-void']),
  ),
  boardRadiusLimit: v.nullable(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(10))),
  disabledPowers: v.array(v.picklist(POWER_NAMES)),
  voidPoints: v.optional(v.pipe(v.number(), v.integer(), v.minValue(-5), v.maxValue(5))),
  luckDrawCount: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(7))),
  turnOrderMode: v.optional(
    v.picklist(['move-then-play', 'play-then-move', 'play-move-power', 'choice-per-turn']),
  ),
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
  {
    ...CANONICAL_RULESET,
    id: 'v7-choice-canonical',
    name: '★ Kit 1 · Tactical Purist (Choice · Canonical −1/−1/0 · Stop)',
    description:
      'v7 Wave 3 #1 Open Skill (83.6 Open · 83.5 PM9 · Sk 74.8 · 0.00 DEd): Choice-Per-Turn (19−P), Canonical hazards (+3/−1/−1/0), Auto-Replace Void, Stop on Hazard, Deviance→Sanctuary (Perimeter+Inhabitants), Know-How Remove+Draw 1, Luck Draw 2 Keep 3, Command Positional 3-step.',
    matchPoints: 3,
    mismatchPoints: -1,
    deadEndPenalty: -1,
    voidPoints: 0,
    commandSteps: 3,
    targetPointsByPlayerCount: { 2: 17, 3: 16, 4: 15, 5: 14, 6: 13 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'any-board',
    voidBehavior: 'replace-goal',
    hazardMoveMode: 'stop-on-hazard',
    devianceMode: 'sanctuary',
    knowHowMode: 'remove-and-draw',
    sanctuaryMode: 'perimeter-and-inhabitants',
    luckMode: 'draw2-keep3',
    commandMode: 'positional-only',
    commandController: 'active-player',
  },
  {
    ...CANONICAL_RULESET,
    id: 'v7-choice-spatial-ricochet',
    name: '★ Kit 2 · Spatial Crowd-Pleaser (Choice · Physical 0/−1/−1 · Ricochet)',
    description:
      'v7 Wave 3 #1 Multiplayer 3–6P (85.7 3–6P · 83.3 Open · 0.0% SD all 20 cells · 11.9% sting): Choice-Per-Turn (min(18, 21−P)), Physical Hazards Only (+3/0/−1/−1), Optional Void Swap, Ricochet Bounce, 1-power Sanctuary edit (Know-How→Sanctuary Self+Perimeter), printed Luck & Deviance, Command Target Picks Forks (5 steps).',
    matchPoints: 3,
    mismatchPoints: 0,
    deadEndPenalty: -1,
    voidPoints: -1,
    commandSteps: 5,
    targetPointsByPlayerCount: { 2: 18, 3: 18, 4: 17, 5: 16, 6: 15 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'any-board',
    voidBehavior: 'optional-swap',
    hazardMoveMode: 'ricochet',
    knowHowMode: 'sanctuary',
    devianceMode: 'swap-cards',
    sanctuaryMode: 'self-and-perimeter',
    luckMode: 'discard-and-draw',
    commandMode: 'canonical',
    commandController: 'target-player',
  },
  {
    ...CANONICAL_RULESET,
    id: 'v7-choice-mismatch-flow',
    name: '★ Kit 3 · Fast-Flow Race (Choice · Mismatch −1/0/0 · Stop)',
    description:
      'v7 Wave 3 #1 on PM9 (84.5 PM9 · 83.4 Open · 93.2 Fairness · brisk 32t): Choice-Per-Turn (20−P), Mismatch-Only hazards (+3/−1/0/0), Auto-Replace Void, Stop on Hazard, 1-power Sanctuary edit (Know-How→Sanctuary Self+Perimeter), printed Luck & Deviance, Command Target Picks Forks. Watch for free dead-end dodging.',
    matchPoints: 3,
    mismatchPoints: -1,
    deadEndPenalty: 0,
    voidPoints: 0,
    commandSteps: 5,
    targetPointsByPlayerCount: { 2: 18, 3: 17, 4: 16, 5: 15, 6: 14 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'any-board',
    voidBehavior: 'replace-goal',
    hazardMoveMode: 'stop-on-hazard',
    knowHowMode: 'sanctuary',
    devianceMode: 'swap-cards',
    sanctuaryMode: 'self-and-perimeter',
    luckMode: 'discard-and-draw',
    commandMode: 'canonical',
    commandController: 'target-player',
  },
  {
    ...CANONICAL_RULESET,
    id: 'v7-classic-move-first',
    name: '★ Kit 4 · Classic Move-First Control (Open Table · Physical 0/−1/−1 · Stop)',
    description:
      'v7 Open-Table 1-variable cadence foil vs Kit 2 (78.7 Open · 5/5 OK · 2.6% SD · 0.00 DEd): Move-First (max(10, 14−P)), Physical Hazards Only (+3/0/−1/−1), Optional Void Swap, Stop on Hazard, 1-power Sanctuary edit (Know-How→Sanctuary Self+Perimeter), Command Target Picks Forks. Open Table recommended.',
    matchPoints: 3,
    mismatchPoints: 0,
    deadEndPenalty: -1,
    voidPoints: -1,
    commandSteps: 5,
    targetPointsByPlayerCount: { 2: 12, 3: 11, 4: 10, 5: 10, 6: 10 },
    turnOrderMode: 'move-then-play',
    boardModifyScope: 'any-board',
    voidBehavior: 'optional-swap',
    hazardMoveMode: 'stop-on-hazard',
    knowHowMode: 'sanctuary',
    devianceMode: 'swap-cards',
    sanctuaryMode: 'self-and-perimeter',
    luckMode: 'discard-and-draw',
    commandMode: 'canonical',
    commandController: 'target-player',
  },
  {
    ...CANONICAL_RULESET,
    id: 'v7-playmat-9loop',
    name: '★ v7 Companion · Kit 2 on PM9 Play Mat (9 Alternating Rim Loops)',
    description:
      '37-hex Play Mat with 9 alternating rim U-turn loops + 15 open rim voids using 100% identical base rules & targets to Kit 2 (0.0% SD across 2P–6P). Toggle Play Mat on any Choice kit in Setup.',
    infinitePlaymat: true,
    playmatRimMode: 'half9-loops',
    boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
    placementOverflowMode: 'replace-to-discard',
    matchPoints: 3,
    mismatchPoints: 0,
    deadEndPenalty: -1,
    voidPoints: -1,
    commandSteps: 5,
    targetPointsByPlayerCount: { 2: 18, 3: 18, 4: 17, 5: 16, 6: 15 },
    turnOrderMode: 'choice-per-turn',
    boardModifyScope: 'any-board',
    voidBehavior: 'optional-swap',
    hazardMoveMode: 'ricochet',
    knowHowMode: 'sanctuary',
    devianceMode: 'swap-cards',
    sanctuaryMode: 'self-and-perimeter',
    luckMode: 'discard-and-draw',
    commandMode: 'canonical',
    commandController: 'target-player',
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
