import * as v from 'valibot';

export const SWEEP_BOARD_VALUES = ['open', 'pm18', 'pm9'] as const;
export const SWEEP_TURN_ORDER_VALUES = ['choice', 'move-first', 'play-then-move'] as const;
export const SWEEP_MOVE_STEPS_VALUES = ['5'] as const;
export const SWEEP_POWER_USE_VALUES = ['mandatory', 'optional'] as const;
export const SWEEP_HAZARD_VALUES = [
  'physical-only',
  'canonical',
  'mismatch-only',
  'all-three',
] as const;
export const SWEEP_VOID_RULE_VALUES = ['optional-swap', 'auto-replace'] as const;
export const SWEEP_GOAL_SWAP_VALUES = ['blind-top', 'draw2-pick1', 'crossroads3'] as const;
export const SWEEP_FRESH_HEX_VALUES = ['off', 'once-per-turn', 'exclude-turn-start'] as const;
export const SWEEP_HAZARD_MOVE_VALUES = ['stop', 'ricochet-walls-stop-void', 'ricochet'] as const;
export const SWEEP_LUCK_VALUES = [
  'draw3-keep3',
  'draw2-keep3',
  'replace-hand',
  'top-deck-power',
  'sanctuary',
] as const;
export const SWEEP_SANCTUARY_SLOT_VALUES = ['none', 'know-how', 'luck', 'deviance'] as const;
export const SWEEP_SANCTUARY_MODE_VALUES = [
  'perim-only',
  'perim-inhab',
  'self-and-perim',
  'self-only',
  'self-or-perim',
] as const;
export const SWEEP_KNOW_HOW_VALUES = ['remove-only', 'remove-and-draw'] as const;
export const SWEEP_COMMAND_VALUES = ['canon5', 'pos5', 'canon3', 'pos3', 'hijack3'] as const;
export const SWEEP_DECK_EXHAUSTION_VALUES = ['reshuffle', 'no-reshuffle-sd'] as const;
export const SWEEP_MARKET_MODE_VALUES = ['blind-deck', 'open-2', 'open-3'] as const;
export const SWEEP_CHAPTERS_MODE_VALUES = [
  'off',
  'midlife-50',
  'late-twist-66',
  'three-act-33-66',
] as const;
export const SWEEP_SIDE_HUSTLE_MODE_VALUES = [
  'off',
  'luck-only',
  'know-how-only',
  'greed-only',
] as const;
export const SWEEP_GREED_REINVENTION_VALUES = ['off', 'on'] as const;
export const SWEEP_LAST_LAP_FINALE_VALUES = ['off', 'on'] as const;
export const SWEEP_MID_STRIDE_PLAY_VALUES = ['off', 'on'] as const;
export const SWEEP_CREATIVITY_MODE_VALUES = ['board-only', 'board-or-market'] as const;
export const SWEEP_FAITH_MODE_VALUES = ['own-goal-only', 'table-goal-fallback'] as const;
export const SWEEP_TWO_PLAYER_MODE_VALUES = [
  'standard',
  'twin-explorers-min',
  'twin-explorers-sum',
] as const;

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

export function resolveSweepMoveSteps(
  axes: Pick<SweepAxes, 'move_steps'>,
): readonly (typeof SWEEP_MOVE_STEPS_VALUES)[number][] {
  return axes.move_steps && axes.move_steps.length > 0 ? axes.move_steps : ['5'];
}

export function resolveSweepPowerUse(
  axes: Pick<SweepAxes, 'power_use'>,
): readonly (typeof SWEEP_POWER_USE_VALUES)[number][] {
  return axes.power_use && axes.power_use.length > 0 ? axes.power_use : ['mandatory'];
}

export function resolveSweepFreshHex(
  axes: Pick<SweepAxes, 'fresh_hex'>,
): readonly (typeof SWEEP_FRESH_HEX_VALUES)[number][] {
  return axes.fresh_hex && axes.fresh_hex.length > 0 ? axes.fresh_hex : ['off'];
}

export function resolveSweepGoalSwap(
  axes: Pick<SweepAxes, 'goal_swap'>,
): readonly (typeof SWEEP_GOAL_SWAP_VALUES)[number][] {
  return axes.goal_swap && axes.goal_swap.length > 0 ? axes.goal_swap : ['blind-top'];
}

export function resolveSweepMarketMode(
  axes: Pick<SweepAxes, 'market_mode'>,
): readonly (typeof SWEEP_MARKET_MODE_VALUES)[number][] {
  return axes.market_mode && axes.market_mode.length > 0 ? axes.market_mode : ['blind-deck'];
}

export function resolveSweepChaptersMode(
  axes: Pick<SweepAxes, 'chapters_mode'>,
): readonly (typeof SWEEP_CHAPTERS_MODE_VALUES)[number][] {
  return axes.chapters_mode && axes.chapters_mode.length > 0 ? axes.chapters_mode : ['off'];
}

export function resolveSweepSideHustleMode(
  axes: Pick<SweepAxes, 'side_hustle_mode'>,
): readonly (typeof SWEEP_SIDE_HUSTLE_MODE_VALUES)[number][] {
  return axes.side_hustle_mode && axes.side_hustle_mode.length > 0
    ? axes.side_hustle_mode
    : ['off'];
}

export function resolveSweepGreedReinvention(
  axes: Pick<SweepAxes, 'greed_reinvention'>,
): readonly (typeof SWEEP_GREED_REINVENTION_VALUES)[number][] {
  return axes.greed_reinvention && axes.greed_reinvention.length > 0
    ? axes.greed_reinvention
    : ['off'];
}

export function resolveSweepLastLapFinale(
  axes: Pick<SweepAxes, 'last_lap_finale'>,
): readonly (typeof SWEEP_LAST_LAP_FINALE_VALUES)[number][] {
  return axes.last_lap_finale && axes.last_lap_finale.length > 0 ? axes.last_lap_finale : ['off'];
}

export function resolveSweepMidStridePlay(
  axes: Pick<SweepAxes, 'mid_stride_play'>,
): readonly (typeof SWEEP_MID_STRIDE_PLAY_VALUES)[number][] {
  return axes.mid_stride_play && axes.mid_stride_play.length > 0 ? axes.mid_stride_play : ['off'];
}

export function resolveSweepCreativityMode(
  axes: Pick<SweepAxes, 'creativity_mode'>,
): readonly (typeof SWEEP_CREATIVITY_MODE_VALUES)[number][] {
  return axes.creativity_mode && axes.creativity_mode.length > 0
    ? axes.creativity_mode
    : ['board-only'];
}

export function resolveSweepFaithMode(
  axes: Pick<SweepAxes, 'faith_mode'>,
): readonly (typeof SWEEP_FAITH_MODE_VALUES)[number][] {
  return axes.faith_mode && axes.faith_mode.length > 0 ? axes.faith_mode : ['own-goal-only'];
}

export function resolveSweepTwoPlayerMode(
  axes: Pick<SweepAxes, 'two_player_mode'>,
): readonly (typeof SWEEP_TWO_PLAYER_MODE_VALUES)[number][] {
  return axes.two_player_mode && axes.two_player_mode.length > 0
    ? axes.two_player_mode
    : ['standard'];
}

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
