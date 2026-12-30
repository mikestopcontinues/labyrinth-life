import {
  applyCompactAxisOverrides,
  CANONICAL_RULESET_DEFAULTS,
  RULESET_ENUM_VALUES,
  RULESET_NUMERIC_BOUNDS,
  validateRulesetCoherence,
  type AxisId,
  type PlaymatRimMode,
  type RulesetCoherenceResult,
  type RulesetCoherenceViolation,
} from '@lablife/contract';
import * as v from 'valibot';
import { INFINITE_PLAYMAT_RADIUS } from './hex';
import { POWER_NAMES, type RulesetConfig } from './types';

const intRange = (bounds: { readonly min: number; readonly max: number }) =>
  v.pipe(v.number(), v.integer(), v.minValue(bounds.min), v.maxValue(bounds.max));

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
  commandSteps: intRange(RULESET_NUMERIC_BOUNDS.commandSteps),
  matchPoints: intRange(RULESET_NUMERIC_BOUNDS.matchPoints),
  mismatchPoints: intRange(RULESET_NUMERIC_BOUNDS.mismatchPoints),
  deadEndPenalty: intRange(RULESET_NUMERIC_BOUNDS.deadEndPenalty),
  allowNegativeScores: v.boolean(),
  initialHandSize: intRange(RULESET_NUMERIC_BOUNDS.initialHandSize),
  targetPointsByPlayerCount: v.record(v.string(), v.pipe(v.number(), v.integer(), v.minValue(1))),
  connectivityMode: v.picklist(RULESET_ENUM_VALUES.connectivityMode),
  reorientMustFlip: v.boolean(),
  powerChainMode: v.picklist(RULESET_ENUM_VALUES.powerChainMode),
  maxChainDepth: v.nullable(intRange(RULESET_NUMERIC_BOUNDS.maxChainDepth)),
  commandCanWinOnOtherTurn: v.boolean(),
  stealthScoring: v.picklist(RULESET_ENUM_VALUES.stealthScoring),
  stealthAllowRevisitCard: v.boolean(),
  deckExhaustionMode: v.picklist(RULESET_ENUM_VALUES.deckExhaustionMode),
  voidOnEmptyDeck: v.picklist(RULESET_ENUM_VALUES.voidOnEmptyDeck),
  greedChainLimit: v.nullable(intRange(RULESET_NUMERIC_BOUNDS.greedChainLimit)),
  deadlockMode: v.picklist(RULESET_ENUM_VALUES.deadlockMode),
  placementOverflowMode: v.picklist(RULESET_ENUM_VALUES.placementOverflowMode),
  infinitePlaymat: v.boolean(),
  playmatRimMode: v.optional(v.picklist(RULESET_ENUM_VALUES.playmatRimMode)),
  overdriveMode: v.optional(v.picklist(RULESET_ENUM_VALUES.overdriveMode)),
  devianceMode: v.optional(v.picklist(RULESET_ENUM_VALUES.devianceMode)),
  knowHowMode: v.optional(v.picklist(RULESET_ENUM_VALUES.knowHowMode)),
  sanctuaryMode: v.optional(v.picklist(RULESET_ENUM_VALUES.sanctuaryMode)),
  luckMode: v.optional(v.picklist(RULESET_ENUM_VALUES.luckMode)),
  commandMode: v.optional(v.picklist(RULESET_ENUM_VALUES.commandMode)),
  voidBehavior: v.optional(v.picklist(RULESET_ENUM_VALUES.voidBehavior)),
  hazardMoveMode: v.optional(v.picklist(RULESET_ENUM_VALUES.hazardMoveMode)),
  boardRadiusLimit: v.nullable(intRange(RULESET_NUMERIC_BOUNDS.boardRadiusLimit)),
  disabledPowers: v.array(v.picklist(POWER_NAMES)),
  voidPoints: v.optional(intRange(RULESET_NUMERIC_BOUNDS.voidPoints)),
  luckDrawCount: v.optional(intRange(RULESET_NUMERIC_BOUNDS.luckDrawCount)),
  turnOrderMode: v.optional(v.picklist(RULESET_ENUM_VALUES.turnOrderMode)),
  boardModifyScope: v.optional(v.picklist(RULESET_ENUM_VALUES.boardModifyScope)),
  placementScope: v.optional(v.picklist(RULESET_ENUM_VALUES.placementScope)),
  sabotageCooldownTurns: v.optional(intRange(RULESET_NUMERIC_BOUNDS.sabotageCooldownTurns)),
  avatarSinglePowerGoal: v.optional(v.boolean()),
  avatarAbilityCharges: v.optional(intRange(RULESET_NUMERIC_BOUNDS.avatarAbilityCharges)),
  optionalPower: v.optional(v.boolean()),
  freshHexMode: v.optional(v.picklist(RULESET_ENUM_VALUES.freshHexMode)),
  goalSwapMode: v.optional(v.picklist(RULESET_ENUM_VALUES.goalSwapMode)),
  greedReinvention: v.optional(v.boolean()),
  chaptersMode: v.optional(v.picklist(RULESET_ENUM_VALUES.chaptersMode)),
  sideHustleMode: v.optional(v.picklist(RULESET_ENUM_VALUES.sideHustleMode)),
  lastLapFinale: v.optional(v.boolean()),
  midStridePlay: v.optional(v.boolean()),
  marketMode: v.optional(v.picklist(RULESET_ENUM_VALUES.marketMode)),
  creativityMode: v.optional(v.picklist(RULESET_ENUM_VALUES.creativityMode)),
  faithMode: v.optional(v.picklist(RULESET_ENUM_VALUES.faithMode)),
  twoPlayerMode: v.optional(v.picklist(RULESET_ENUM_VALUES.twoPlayerMode)),
});

export const CANONICAL_RULESET: RulesetConfig = {
  ...CANONICAL_RULESET_DEFAULTS,
  id: 'canonical',
  name: 'Canonical',
  description:
    'Updated canonical Labyrinth Life rules: score floor 0, non-repeating power chains, unlimited GREED, reshuffle discard then Sudden Death on exhaustion, deadlock = tie, replacement overflow, islands allowed.',
  targetPointsByPlayerCount: CANONICAL_TARGET_POINTS,
};

const V8_TARGET_LADDER: Readonly<Record<number, number>> = {
  2: 24,
  3: 20,
  4: 18,
  5: 16,
  6: 15,
};

const withAxisPreset = (
  base: RulesetConfig,
  meta: {
    readonly id: string;
    readonly name: string;
    readonly description: string;
    readonly targetPointsByPlayerCount?: Readonly<Record<number, number>>;
  },
  axes: Readonly<Partial<Record<AxisId, string>>>,
  extra?: Partial<RulesetConfig>,
): RulesetConfig => ({
  ...base,
  ...applyCompactAxisOverrides(base, axes),
  ...extra,
  id: meta.id,
  name: meta.name,
  description: meta.description,
  targetPointsByPlayerCount: meta.targetPointsByPlayerCount ?? base.targetPointsByPlayerCount,
});

export const CANONICAL_ONLINE_RULESET: RulesetConfig = withAxisPreset(
  CANONICAL_RULESET,
  {
    id: 'v8-kit1-double-crown',
    name: 'Canonical (Kit 1 · Double-Crown)',
    description:
      'Present canonical Labyrinth Life rules: Choice-per-Turn, +3 match / 0 mismatch / −1 dead-end / −1 void, Optional Void Swap, Stop on Hazard, Luck Draw 3 Keep 3, Deviance → Sanctuary (7-card ring + inhabitants), Know-How Remove-Only, Command target picks forks, targets 24/20/18/16/15.',
    targetPointsByPlayerCount: V8_TARGET_LADDER,
  },
  {
    'turn-order': 'choice',
    hazards: 'physical-only',
    'void-rule': 'optional-swap',
    'hazard-move': 'stop',
    command: 'canon5',
    'sanctuary-slot': 'deviance',
    'sanctuary-mode': 'perim-inhab',
    'know-how-override': 'remove-only',
    luck: 'draw3-keep3',
  },
  { matchPoints: 3 },
);

export const RULESET_PRESETS: readonly RulesetConfig[] = [
  CANONICAL_ONLINE_RULESET,
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'v8-kit2-simpler-ring',
      name: '★ Kit 2 · Simpler Ring (Choice · Physical 0/−1/−1 · Stop · Perim-Only)',
      description:
        'v8 #2 Open (Joint5 90.09 · AI 5P 86.35 · BGG 7.793) & #1 PM18 Play Mat (Joint 89.34 · 0.0% SD): Identical to Kit 1 except Deviance→Sanctuary protects only the 7-card perimeter (no inhabitant shielding from Charm/Command) — simpler ring-only bookkeeping.',
    },
    { 'sanctuary-mode': 'perim-only' },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'v8-kit3-max-bgg-open',
      name: '★ Kit 3 · Max BGG Open (Choice · Physical 0/−1/−1 · Stop · KH→Sanctuary)',
      description:
        'v8 Highest Open-Table BGG (Joint5 89.95 · AI 5P 85.47 · BGG 7.822 · Core 8.098 · Churn 1.02%): Identical to Kit 1 except Know-How→Sanctuary (Self+Perimeter) while keeping printed Deviance (Swap Cards). Best on Open Table (zero card-removal powers crowd bounded Play Mats).',
    },
    { 'sanctuary-slot': 'know-how', 'sanctuary-mode': 'self-and-perim' },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'v8-kit4-purist-1edit',
      name: '★ Kit 4 · 1-Edit Purist (Choice · Physical 0/−1/−1 · Stop · Printed Luck)',
      description:
        'v8 Minimal-Card-Edit Foil (Joint5 89.44 Open / 90.23 at 24/19/17/16/15 · PM9 min 83.49 · 0.0% SD everywhere): Identical to Kit 1 except Luck stays printed Replace Hand (strict 3-card cap) — only 1 power replacement across all 16 cards and zero Draw-3-Keep-3 sift downtime.',
    },
    { luck: 'replace-hand' },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'v8-kit1-playmat-pm9',
      name: '★ Companion · Kit 1 on PM9 Play Mat (9 Alternating Rim Loops)',
      description:
        '37-hex Play Mat with 9 alternating rim U-turn loops + 15 open rim voids using 100% identical base rules & targets (24/20/18/16/15) to Kit 1 (v8 #1 Play Mat: Joint 89.56 · AI 84.74 · BGG 7.814 · 0.0% SD).',
    },
    { board: 'pm9' },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'mp-frontier-open',
      name: 'Frontier · Open Table (n=17 · Joint5 92.10)',
      description:
        'Top measured Open-table candidate in mp-sweep (n=17, exploratory — not yet 192-game confirmed): Choice, Physical 0/−1/−1, Stop, Draw3-Keep3, Know-How→Sanctuary (Self or Perim), Hijack-3 Command, Optional Power, Draw2-Pick1 Goal Swap, 3-Act Chapters, Greed+, Table-Goal Faith, 2P Twin Explorers Sum, T* 26/21/20/18.',
      targetPointsByPlayerCount: { 2: 26, 3: 21, 4: 20, 5: 18, 6: 18 },
    },
    {
      board: 'open',
      'sanctuary-slot': 'know-how',
      'sanctuary-mode': 'self-or-perim',
      command: 'hijack3',
      'power-use': 'optional',
      'fresh-hex': 'off',
      'goal-swap': 'draw2-pick1',
      chapters: 'three-act-33-66',
      'side-hustle': 'off',
      'greed-reinvention': 'on',
      'last-lap': 'off',
      'mid-stride': 'off',
      faith: 'table-goal-fallback',
      'two-player-mode': 'twin-explorers-sum',
    },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'mp-frontier-pm18',
      name: 'Frontier · PM18 Play Mat (n=14 · Joint5 92.27)',
      description:
        'Top measured 37-hex PM18 candidate in mp-sweep (n=14, exploratory — not yet 192-game confirmed): Ricochet walls / stop voids, Know-How→Sanctuary (Perim + Inhab), Hijack-3 Command, Optional Power, Late-Twist Chapters, Know-How Side Hustle, Greed+, Last Lap, Table-Goal Faith, 2P Twin Explorers Sum, T* 29/22/21/18.',
      targetPointsByPlayerCount: { 2: 29, 3: 22, 4: 21, 5: 18, 6: 18 },
    },
    {
      board: 'pm18',
      'hazard-move': 'ricochet-walls-stop-void',
      'sanctuary-slot': 'know-how',
      'sanctuary-mode': 'perim-inhab',
      command: 'hijack3',
      'power-use': 'optional',
      'fresh-hex': 'off',
      'goal-swap': 'blind-top',
      chapters: 'late-twist-66',
      'side-hustle': 'know-how-only',
      'greed-reinvention': 'on',
      'last-lap': 'on',
      'mid-stride': 'off',
      faith: 'table-goal-fallback',
      'two-player-mode': 'twin-explorers-sum',
    },
  ),
  withAxisPreset(
    CANONICAL_ONLINE_RULESET,
    {
      id: 'mp-frontier-pm9',
      name: 'Frontier · PM9 Play Mat (n=11 · Joint5 91.98)',
      description:
        'Top measured 37-hex PM9 candidate in mp-sweep (n=11, exploratory — not yet 192-game confirmed): Stop, Draw2-Keep3 Luck, Know-How→Sanctuary (Self or Perim), Hijack-3 Command, Optional Power, Fresh Hex once/turn, Draw2-Pick1 Goal Swap, 3-Act Chapters, Greed Side Hustle, Greed+, Table-Goal Faith, 2P Twin Explorers Sum, T* 27/21/20/18.',
      targetPointsByPlayerCount: { 2: 27, 3: 21, 4: 20, 5: 18, 6: 18 },
    },
    {
      board: 'pm9',
      luck: 'draw2-keep3',
      'sanctuary-slot': 'know-how',
      'sanctuary-mode': 'self-or-perim',
      command: 'hijack3',
      'power-use': 'optional',
      'fresh-hex': 'once-per-turn',
      'goal-swap': 'draw2-pick1',
      chapters: 'three-act-33-66',
      'side-hustle': 'greed-only',
      'greed-reinvention': 'on',
      'last-lap': 'off',
      'mid-stride': 'off',
      faith: 'table-goal-fallback',
      'two-player-mode': 'twin-explorers-sum',
    },
  ),
  CANONICAL_RULESET,
  withAxisPreset(
    CANONICAL_RULESET,
    {
      id: 'infinite-playmat',
      name: 'Infinite Play Mat (37 Hexes · 18 Loops)',
      description:
        '37-hex playmat with 18 smooth rim U-turn loops (6 bold power colors × 3), 6 open corner voids, and card replacement to discard.',
    },
    { board: 'pm18' },
  ),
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

export { validateRulesetCoherence, type RulesetCoherenceResult, type RulesetCoherenceViolation };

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
