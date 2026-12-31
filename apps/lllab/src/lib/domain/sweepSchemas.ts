import { AXIS_BY_SWEEP_KEY, SWEEP_AXIS_OPTION_VALUES, type SweepAxisKey } from '@lablife/contract';
import * as v from 'valibot';
import { POWER_HUES, RULE_CATEGORIES, type RuleCategoryKey } from './rulesetMetadata';

const SWEEP_BOARD_VALUES = SWEEP_AXIS_OPTION_VALUES.board;
const SWEEP_HAZARD_MOVE_VALUES = SWEEP_AXIS_OPTION_VALUES.hazard_move;
const SWEEP_FRESH_HEX_VALUES = SWEEP_AXIS_OPTION_VALUES.fresh_hex;
const SWEEP_GOAL_SWAP_VALUES = SWEEP_AXIS_OPTION_VALUES.goal_swap;
const SWEEP_SANCTUARY_SLOT_VALUES = SWEEP_AXIS_OPTION_VALUES.sanctuary_slot;
const SWEEP_SANCTUARY_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.sanctuary_mode;
const SWEEP_LUCK_VALUES = SWEEP_AXIS_OPTION_VALUES.luck;
const SWEEP_PHILOSOPHY_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.philosophy_mode;
const SWEEP_COMMAND_VALUES = SWEEP_AXIS_OPTION_VALUES.command;
const SWEEP_STEALTH_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.stealth_mode;
const SWEEP_CHARM_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.charm_mode;
const SWEEP_CHAPTERS_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.chapters_mode;
const SWEEP_SIDE_HUSTLE_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.side_hustle_mode;
const SWEEP_GREED_REINVENTION_VALUES = SWEEP_AXIS_OPTION_VALUES.greed_reinvention;

export const WARN_YELLOW_CONFIGS = 5_000;
export const WARN_ORANGE_CONFIGS = 15_000;
export const LAZY_SURROGATE_THRESHOLD = 30_000;
export const TARGET_RANGE_MIN_BOUND = 3;
export const TARGET_RANGE_MAX_BOUND = 50;

const TargetRangeSchema = v.object({
  min: v.pipe(
    v.number(),
    v.integer(),
    v.minValue(TARGET_RANGE_MIN_BOUND),
    v.maxValue(TARGET_RANGE_MAX_BOUND),
  ),
  max: v.pipe(
    v.number(),
    v.integer(),
    v.minValue(TARGET_RANGE_MIN_BOUND),
    v.maxValue(TARGET_RANGE_MAX_BOUND),
  ),
  coarseStep: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(10)), 3),
});

export type TargetRange = v.InferOutput<typeof TargetRangeSchema>;

export const DEFAULT_TARGET_RANGE: TargetRange = {
  min: 10,
  max: 34,
  coarseStep: 3,
};

const SweepAxesSchema = v.object({
  board: v.pipe(v.array(v.picklist(SWEEP_BOARD_VALUES)), v.minLength(1)),
  hazard_move: v.pipe(v.array(v.picklist(SWEEP_HAZARD_MOVE_VALUES)), v.minLength(1)),
  fresh_hex: v.optional(v.array(v.picklist(SWEEP_FRESH_HEX_VALUES))),
  goal_swap: v.optional(v.array(v.picklist(SWEEP_GOAL_SWAP_VALUES))),
  sanctuary_slot: v.pipe(v.array(v.picklist(SWEEP_SANCTUARY_SLOT_VALUES)), v.minLength(1)),
  sanctuary_mode: v.array(v.picklist(SWEEP_SANCTUARY_MODE_VALUES)),
  luck: v.array(v.picklist(SWEEP_LUCK_VALUES)),
  philosophy_mode: v.optional(v.array(v.picklist(SWEEP_PHILOSOPHY_MODE_VALUES))),
  command: v.pipe(v.array(v.picklist(SWEEP_COMMAND_VALUES)), v.minLength(1)),
  stealth_mode: v.optional(v.array(v.picklist(SWEEP_STEALTH_MODE_VALUES))),
  charm_mode: v.optional(v.array(v.picklist(SWEEP_CHARM_MODE_VALUES))),
  chapters_mode: v.optional(v.array(v.picklist(SWEEP_CHAPTERS_MODE_VALUES))),
  side_hustle_mode: v.optional(v.array(v.picklist(SWEEP_SIDE_HUSTLE_MODE_VALUES))),
  greed_reinvention: v.optional(v.array(v.picklist(SWEEP_GREED_REINVENTION_VALUES))),
});

export type SweepAxes = v.InferOutput<typeof SweepAxesSchema>;

export type NonTargetSweepAxisKey = keyof SweepAxes;

interface SweepOptionMeta {
  readonly value: string;
  readonly label: string;
  readonly hint: string;
  readonly swatch?: string;
}

export interface SweepAxisMeta {
  readonly key: NonTargetSweepAxisKey;
  readonly group: RuleCategoryKey;
  readonly label: string;
  readonly description: string;
  readonly coreValues: readonly string[];
  readonly options: readonly SweepOptionMeta[];
}

const isSweepAxisKey = (key: string): key is SweepAxisKey =>
  Object.prototype.hasOwnProperty.call(AXIS_BY_SWEEP_KEY, key);

export const SWEEP_AXIS_META: readonly SweepAxisMeta[] = RULE_CATEGORIES.flatMap((cat) =>
  cat.axes.filter(isSweepAxisKey).map((key): SweepAxisMeta => {
    const spec = AXIS_BY_SWEEP_KEY[key];
    return {
      key,
      group: spec.sweepGroup,
      label: spec.label,
      description: spec.description,
      coreValues: spec.options.filter((o) => o.sweepCore).map((o) => o.value),
      options: spec.options
        .filter((o) => o.inSweep)
        .map((o) => {
          const swatch = o.powerSwatch ? POWER_HUES[o.powerSwatch] : undefined;
          return {
            value: o.value,
            label: key === 'sanctuary_slot' && o.value !== 'none' ? `Replaces ${o.label}` : o.label,
            hint: o.hint,
            ...(swatch ? { swatch } : {}),
          };
        }),
    };
  }),
);

const resolveOptList = <T extends string>(
  list: readonly T[] | undefined,
  fallback: T,
): readonly T[] => (list && list.length > 0 ? list : [fallback]);

export const resolveSweepFreshHex = (axes: Pick<SweepAxes, 'fresh_hex'>) =>
  resolveOptList(axes.fresh_hex, 'off');
export const resolveSweepGoalSwap = (axes: Pick<SweepAxes, 'goal_swap'>) =>
  resolveOptList(axes.goal_swap, 'draw2-pick1');
export const resolveSweepPhilosophyMode = (axes: Pick<SweepAxes, 'philosophy_mode'>) =>
  resolveOptList(axes.philosophy_mode, 'discard-blind-top');
export const resolveSweepStealthMode = (axes: Pick<SweepAxes, 'stealth_mode'>) =>
  resolveOptList(axes.stealth_mode, 'white-only');
export const resolveSweepCharmMode = (axes: Pick<SweepAxes, 'charm_mode'>) =>
  resolveOptList(axes.charm_mode, 'flip-only');
export const resolveSweepChaptersMode = (axes: Pick<SweepAxes, 'chapters_mode'>) =>
  resolveOptList(axes.chapters_mode, 'off');
export const resolveSweepSideHustleMode = (axes: Pick<SweepAxes, 'side_hustle_mode'>) =>
  resolveOptList(axes.side_hustle_mode, 'off');
export const resolveSweepGreedReinvention = (axes: Pick<SweepAxes, 'greed_reinvention'>) =>
  resolveOptList(axes.greed_reinvention, 'on');

const SweepSamplerSchema = v.object({
  maxCellN: v.pipe(v.number(), v.integer(), v.minValue(12), v.maxValue(360)),
  frontierAlpha: v.pipe(v.number(), v.minValue(0), v.maxValue(1)),
  openWeight: v.pipe(v.number(), v.minValue(0.05), v.maxValue(0.95)),
  batchGames: v.pipe(v.number(), v.integer(), v.minValue(600), v.maxValue(3600)),
});

export const SweepConfigSchema = v.object({
  schemaVersion: v.literal(1),
  updatedAt: v.string(),
  updatedBy: v.optional(v.string()),
  axes: SweepAxesSchema,
  targetRange: v.optional(TargetRangeSchema),
  constraints: v.object({
    requireCoherent: v.boolean(),
  }),
  sampler: SweepSamplerSchema,
});

export type SweepConfig = v.InferOutput<typeof SweepConfigSchema>;

export function resolveTargetRange(config: Pick<SweepConfig, 'targetRange'>): TargetRange {
  const tr = config.targetRange;
  if (!tr) return { ...DEFAULT_TARGET_RANGE };
  return {
    min: tr.min,
    max: tr.max,
    coarseStep: tr.coarseStep ?? DEFAULT_TARGET_RANGE.coarseStep,
  };
}

export const SweepStatusSchema = v.object({
  status: v.picklist(['running', 'paused', 'complete', 'error']),
  configUpdatedAt: v.string(),
  activeGridSize: v.number(),
  measuredConfigs: v.number(),
  measuredCells: v.number(),
  totalCells: v.number(),
  walCellCount: v.number(),
  totalGames: v.number(),
  iteration: v.number(),
  evalsPerSec: v.number(),
  gamesPerSec: v.number(),
  lastBatchSummary: v.string(),
  warning: v.optional(v.nullable(v.string())),
  updatedAt: v.string(),
});

export const DEFAULT_SWEEP_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-31T00:00:00Z',
  updatedBy: 'default',
  axes: {
    board: ['open', 'pm18'],
    hazard_move: ['stop', 'ricochet'],
    fresh_hex: ['off', 'once-per-turn'],
    goal_swap: ['blind-top', 'draw2-pick1', 'draw1-pick-hand'],
    sanctuary_slot: ['none', 'know-how', 'luck', 'philosophy'],
    sanctuary_mode: [
      'self-or-perim',
      'self-and-perim',
      'card-only',
      'self-or-card',
      'self-and-card',
    ],
    luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    philosophy_mode: [
      'discard-blind-top',
      'discard-draw2-pick1',
      'discard-draw1-hand',
      'keep-goal-hand',
    ],
    command: ['canon5', 'canon3', 'hijack3'],
    stealth_mode: ['white-only', 'white-or-same-card', 'same-card-only', 'local-teleport'],
    charm_mode: ['flip-only', 'peek-and-swap', 'flip-and-peek'],
    chapters_mode: ['off', 'midlife-50', 'late-twist-66', 'three-act-33-66'],
    side_hustle_mode: ['off', 'luck-only', 'know-how-only', 'greed-only'],
    greed_reinvention: ['off', 'on'],
  },
  targetRange: { ...DEFAULT_TARGET_RANGE },
  constraints: {
    requireCoherent: true,
  },
  sampler: {
    maxCellN: 120,
    frontierAlpha: 0.55,
    openWeight: 0.8,
    batchGames: 1900,
  },
};
