import { AXIS_BY_SWEEP_KEY, SWEEP_AXIS_OPTION_VALUES, type SweepAxisKey } from '@lablife/contract';
import * as v from 'valibot';
import { POWER_HUES, RULE_CATEGORIES, type RuleCategoryKey } from './rulesetMetadata';

export const SWEEP_BOARD_VALUES = SWEEP_AXIS_OPTION_VALUES.board;
export const SWEEP_TURN_ORDER_VALUES = SWEEP_AXIS_OPTION_VALUES.turn_order;
export const SWEEP_MOVE_STEPS_VALUES = ['5'] as const;
export const SWEEP_POWER_USE_VALUES = SWEEP_AXIS_OPTION_VALUES.power_use;
export const SWEEP_HAZARD_VALUES = SWEEP_AXIS_OPTION_VALUES.hazards;
export const SWEEP_VOID_RULE_VALUES = SWEEP_AXIS_OPTION_VALUES.void_rule;
export const SWEEP_GOAL_SWAP_VALUES = SWEEP_AXIS_OPTION_VALUES.goal_swap;
export const SWEEP_FRESH_HEX_VALUES = SWEEP_AXIS_OPTION_VALUES.fresh_hex;
export const SWEEP_HAZARD_MOVE_VALUES = SWEEP_AXIS_OPTION_VALUES.hazard_move;
export const SWEEP_LUCK_VALUES = SWEEP_AXIS_OPTION_VALUES.luck;
export const SWEEP_SANCTUARY_SLOT_VALUES = SWEEP_AXIS_OPTION_VALUES.sanctuary_slot;
export const SWEEP_SANCTUARY_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.sanctuary_mode;
export const SWEEP_KNOW_HOW_VALUES = SWEEP_AXIS_OPTION_VALUES.know_how_override;
export const SWEEP_COMMAND_VALUES = SWEEP_AXIS_OPTION_VALUES.command;
export const SWEEP_DECK_EXHAUSTION_VALUES = SWEEP_AXIS_OPTION_VALUES.deck_exhaustion;
export const SWEEP_MARKET_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.market_mode;
export const SWEEP_CHAPTERS_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.chapters_mode;
export const SWEEP_SIDE_HUSTLE_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.side_hustle_mode;
export const SWEEP_GREED_REINVENTION_VALUES = SWEEP_AXIS_OPTION_VALUES.greed_reinvention;
export const SWEEP_LAST_LAP_FINALE_VALUES = SWEEP_AXIS_OPTION_VALUES.last_lap_finale;
export const SWEEP_MID_STRIDE_PLAY_VALUES = SWEEP_AXIS_OPTION_VALUES.mid_stride_play;
export const SWEEP_CREATIVITY_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.creativity_mode;
export const SWEEP_FAITH_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.faith_mode;
export const SWEEP_TWO_PLAYER_MODE_VALUES = SWEEP_AXIS_OPTION_VALUES.two_player_mode;

export const ZERO_PT_VOID_HAZARDS: ReadonlySet<string> = new Set(['canonical', 'mismatch-only']);

export const WARN_YELLOW_CONFIGS = 5_000;
export const WARN_ORANGE_CONFIGS = 15_000;
export const LAZY_SURROGATE_THRESHOLD = 30_000;
export const TARGET_RANGE_MIN_BOUND = 3;
export const TARGET_RANGE_MAX_BOUND = 50;

export const TargetRangeSchema = v.object({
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
  max: 30,
  coarseStep: 3,
};

export const SweepAxesSchema = v.object({
  board: v.pipe(v.array(v.picklist(SWEEP_BOARD_VALUES)), v.minLength(1)),
  turn_order: v.pipe(v.array(v.picklist(SWEEP_TURN_ORDER_VALUES)), v.minLength(1)),
  hazards: v.pipe(v.array(v.picklist(SWEEP_HAZARD_VALUES)), v.minLength(1)),
  void_rule: v.pipe(v.array(v.picklist(SWEEP_VOID_RULE_VALUES)), v.minLength(1)),
  hazard_move: v.pipe(v.array(v.picklist(SWEEP_HAZARD_MOVE_VALUES)), v.minLength(1)),
  luck: v.array(v.picklist(SWEEP_LUCK_VALUES)),
  sanctuary_slot: v.pipe(v.array(v.picklist(SWEEP_SANCTUARY_SLOT_VALUES)), v.minLength(1)),
  sanctuary_mode: v.array(v.picklist(SWEEP_SANCTUARY_MODE_VALUES)),
  know_how_override: v.array(v.picklist(SWEEP_KNOW_HOW_VALUES)),
  command: v.pipe(v.array(v.picklist(SWEEP_COMMAND_VALUES)), v.minLength(1)),
  deck_exhaustion: v.pipe(v.array(v.picklist(SWEEP_DECK_EXHAUSTION_VALUES)), v.minLength(1)),
  target_ladders: v.optional(v.array(v.string())),
  move_steps: v.optional(v.array(v.picklist(SWEEP_MOVE_STEPS_VALUES))),
  power_use: v.optional(v.array(v.picklist(SWEEP_POWER_USE_VALUES))),
  fresh_hex: v.optional(v.array(v.picklist(SWEEP_FRESH_HEX_VALUES))),
  goal_swap: v.optional(v.array(v.picklist(SWEEP_GOAL_SWAP_VALUES))),
  market_mode: v.optional(v.array(v.picklist(SWEEP_MARKET_MODE_VALUES))),
  chapters_mode: v.optional(v.array(v.picklist(SWEEP_CHAPTERS_MODE_VALUES))),
  side_hustle_mode: v.optional(v.array(v.picklist(SWEEP_SIDE_HUSTLE_MODE_VALUES))),
  greed_reinvention: v.optional(v.array(v.picklist(SWEEP_GREED_REINVENTION_VALUES))),
  last_lap_finale: v.optional(v.array(v.picklist(SWEEP_LAST_LAP_FINALE_VALUES))),
  mid_stride_play: v.optional(v.array(v.picklist(SWEEP_MID_STRIDE_PLAY_VALUES))),
  creativity_mode: v.optional(v.array(v.picklist(SWEEP_CREATIVITY_MODE_VALUES))),
  faith_mode: v.optional(v.array(v.picklist(SWEEP_FAITH_MODE_VALUES))),
  two_player_mode: v.optional(v.array(v.picklist(SWEEP_TWO_PLAYER_MODE_VALUES))),
});

export type SweepAxes = v.InferOutput<typeof SweepAxesSchema>;

export type NonTargetSweepAxisKey = Exclude<keyof SweepAxes, 'target_ladders'>;

export interface SweepOptionMeta {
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
        .filter((o) => o.inSweep && !(key === 'luck' && o.value === 'sanctuary'))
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

export const resolveSweepMoveSteps = (axes: Pick<SweepAxes, 'move_steps'>) =>
  resolveOptList(axes.move_steps, '5');
export const resolveSweepPowerUse = (axes: Pick<SweepAxes, 'power_use'>) =>
  resolveOptList(axes.power_use, 'mandatory');
export const resolveSweepFreshHex = (axes: Pick<SweepAxes, 'fresh_hex'>) =>
  resolveOptList(axes.fresh_hex, 'off');
export const resolveSweepGoalSwap = (axes: Pick<SweepAxes, 'goal_swap'>) =>
  resolveOptList(axes.goal_swap, 'blind-top');
export const resolveSweepMarketMode = (axes: Pick<SweepAxes, 'market_mode'>) =>
  resolveOptList(axes.market_mode, 'blind-deck');
export const resolveSweepChaptersMode = (axes: Pick<SweepAxes, 'chapters_mode'>) =>
  resolveOptList(axes.chapters_mode, 'off');
export const resolveSweepSideHustleMode = (axes: Pick<SweepAxes, 'side_hustle_mode'>) =>
  resolveOptList(axes.side_hustle_mode, 'off');
export const resolveSweepGreedReinvention = (axes: Pick<SweepAxes, 'greed_reinvention'>) =>
  resolveOptList(axes.greed_reinvention, 'off');
export const resolveSweepLastLapFinale = (axes: Pick<SweepAxes, 'last_lap_finale'>) =>
  resolveOptList(axes.last_lap_finale, 'off');
export const resolveSweepMidStridePlay = (axes: Pick<SweepAxes, 'mid_stride_play'>) =>
  resolveOptList(axes.mid_stride_play, 'off');
export const resolveSweepCreativityMode = (axes: Pick<SweepAxes, 'creativity_mode'>) =>
  resolveOptList(axes.creativity_mode, 'board-only');
export const resolveSweepFaithMode = (axes: Pick<SweepAxes, 'faith_mode'>) =>
  resolveOptList(axes.faith_mode, 'own-goal-only');
export const resolveSweepTwoPlayerMode = (axes: Pick<SweepAxes, 'two_player_mode'>) =>
  resolveOptList(axes.two_player_mode, 'standard');

export const SweepSamplerSchema = v.object({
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

export type SweepStatus = v.InferOutput<typeof SweepStatusSchema>;

export const DEFAULT_SWEEP_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-27T00:00:00Z',
  updatedBy: 'default',
  axes: {
    board: ['open', 'pm9'],
    turn_order: ['choice'],
    hazards: ['physical-only'],
    void_rule: ['optional-swap'],
    hazard_move: ['stop', 'ricochet'],
    luck: ['draw2-keep3', 'draw3-keep3'],
    sanctuary_slot: ['know-how', 'luck'],
    sanctuary_mode: ['self-or-perim', 'self-and-perim'],
    know_how_override: ['remove-only'],
    command: ['hijack3', 'canon3'],
    deck_exhaustion: ['reshuffle'],
    move_steps: ['5'],
    power_use: ['optional'],
    fresh_hex: ['once-per-turn', 'off'],
    goal_swap: ['draw2-pick1', 'blind-top'],
    market_mode: ['blind-deck', 'open-2', 'open-3'],
    chapters_mode: ['off', 'midlife-50', 'three-act-33-66'],
    side_hustle_mode: ['off', 'luck-only', 'know-how-only', 'greed-only'],
    greed_reinvention: ['off', 'on'],
    last_lap_finale: ['off', 'on'],
    mid_stride_play: ['off', 'on'],
    creativity_mode: ['board-only'],
    faith_mode: ['own-goal-only'],
    two_player_mode: ['standard', 'twin-explorers-sum'],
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
