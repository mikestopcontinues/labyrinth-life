import * as v from 'valibot';
import { POWER_NAMES, type RulesetConfig } from './types';

export const CANONICAL_TARGET_POINTS: Readonly<Record<number, number>> = {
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
  maxChainDepth: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(20)),
  commandController: v.picklist(['active-player', 'target-player']),
  commandCanWinOnOtherTurn: v.boolean(),
  stealthScoring: v.picklist(['all-entered', 'destination-only']),
  voidOnEmptyDeck: v.picklist(['keep-goal', 'draw-discard', 'no-goal']),
  greedChainLimit: v.pipe(v.number(), v.integer(), v.minValue(0), v.maxValue(10)),
  boardRadiusLimit: v.nullable(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(10))),
  disabledPowers: v.array(v.picklist(POWER_NAMES)),
});

export const CANONICAL_RULESET: RulesetConfig = {
  id: 'canonical',
  name: 'Canonical (with Safety Guards)',
  description:
    'Official 3-page Labyrinth Life rules with minimal loop/empty-deck safety guards discovered via everystate.',
  stepsPerMove: 5,
  gustoSteps: 5,
  commandSteps: 5,
  matchPoints: 2,
  mismatchPoints: -1,
  deadEndPenalty: -1,
  allowNegativeScores: true,
  initialHandSize: 5,
  targetPointsByPlayerCount: CANONICAL_TARGET_POINTS,
  connectivityMode: 'touched-only',
  reorientMustFlip: true,
  powerChainMode: 'no-repeat-source',
  maxChainDepth: 8,
  commandController: 'active-player',
  commandCanWinOnOtherTurn: true,
  stealthScoring: 'all-entered',
  voidOnEmptyDeck: 'draw-discard',
  greedChainLimit: 2,
  boardRadiusLimit: null,
  disabledPowers: [],
};

export const RULESET_PRESETS: readonly RulesetConfig[] = [
  CANONICAL_RULESET,
  {
    ...CANONICAL_RULESET,
    id: 'no-negative-scores',
    name: 'Floor Scores at 0',
    description: 'Prevents runaway negative spirals by clamping scores at 0.',
    allowNegativeScores: false,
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
    id: 'no-repeat-power-chain',
    name: 'No Repeat Powers in Chain',
    description: 'FAITH/WIT/LUST chains cannot invoke the same power name twice in one turn.',
    powerChainMode: 'no-repeat-power',
    maxChainDepth: 4,
  },
  {
    ...CANONICAL_RULESET,
    id: 'nerf-gusto-command-4',
    name: 'Gusto & Command = 4 Steps',
    description: 'Tests dialing back GUSTO and COMMAND from 5 tiles to 4 tiles for balance.',
    gustoSteps: 4,
    commandSteps: 4,
  },
  {
    ...CANONICAL_RULESET,
    id: 'tight-board-skyscraper',
    name: 'Compact Table (Skyscraper Mode)',
    description: 'Caps maze radius to 2 hex rings so skyscraper stacking activates during play.',
    boardRadiusLimit: 2,
  },
];

export const getDefaultTargetPoints = (
  playerCount: number,
  ruleset: RulesetConfig = CANONICAL_RULESET,
): number => {
  return ruleset.targetPointsByPlayerCount[playerCount] ?? Math.max(6, 27 - playerCount * 3);
};

export const createRuleset = (overrides: Partial<RulesetConfig> = {}): RulesetConfig => {
  const merged: RulesetConfig = {
    ...CANONICAL_RULESET,
    ...overrides,
    targetPointsByPlayerCount: {
      ...CANONICAL_RULESET.targetPointsByPlayerCount,
      ...overrides.targetPointsByPlayerCount,
    },
    disabledPowers: overrides.disabledPowers ?? CANONICAL_RULESET.disabledPowers,
  };
  v.parse(rulesetSchema, merged);
  return merged;
};
