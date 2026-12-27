import * as v from 'valibot';
import {
  formatAxisValue,
  HAZARD_MOVE_DISPLAY,
  HAZARD_PENALTY_DISPLAY,
  POWER_HUES,
  SANCTUARY_MODE_DISPLAY,
  type RuleCategoryKey,
} from './ruleset';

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
export const DEFAULT_GAMES_PER_SEC = 5.5;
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

const TargetPointSchema = v.pipe(v.number(), v.integer(), v.minValue(7), v.maxValue(36));

export const FixedTargetsSchema = v.object({
  '2': TargetPointSchema,
  '3': TargetPointSchema,
  '4': TargetPointSchema,
  '5': TargetPointSchema,
  '6': TargetPointSchema,
});

export const TargetLadderSchema = v.object({
  id: v.pipe(v.string(), v.minLength(1)),
  label: v.pipe(v.string(), v.minLength(1)),
  mode: v.picklist(['fixed', 'auto']),
  targets: v.optional(FixedTargetsSchema),
  autoOffset: v.optional(v.number()),
});

export type TargetLadder = v.InferOutput<typeof TargetLadderSchema>;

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
  targetLadders: v.optional(v.array(TargetLadderSchema)),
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

export const BUILTIN_TARGET_LADDERS: readonly TargetLadder[] = [
  {
    id: '2p24-3p20-4p18-5p16-6p15',
    label: '24 / 20 / 18 / 16 / 15 (v9 base)',
    mode: 'fixed',
    targets: { '2': 24, '3': 20, '4': 18, '5': 16, '6': 15 },
  },
  {
    id: '2p21-3p18-4p16-5p15-6p14',
    label: '21 / 18 / 16 / 15 / 14 (faster)',
    mode: 'fixed',
    targets: { '2': 21, '3': 18, '4': 16, '5': 15, '6': 14 },
  },
  {
    id: '2p27-3p22-4p20-5p18-6p17',
    label: '27 / 22 / 20 / 18 / 17 (longer)',
    mode: 'fixed',
    targets: { '2': 27, '3': 22, '4': 20, '5': 18, '6': 17 },
  },
  {
    id: '2p18-3p16-4p15-5p14-6p12',
    label: '18 / 16 / 15 / 14 / 12 (short / harsh hazards)',
    mode: 'fixed',
    targets: { '2': 18, '3': 16, '4': 15, '5': 14, '6': 12 },
  },
  {
    id: '2p15-3p14-4p13-5p12-6p11',
    label: '15 / 14 / 13 / 12 / 11 (sprint / move-first)',
    mode: 'fixed',
    targets: { '2': 15, '3': 14, '4': 13, '5': 12, '6': 11 },
  },
  {
    id: 'auto-0',
    label: 'Auto-scaled per ruleset (0)',
    mode: 'auto',
    autoOffset: 0,
  },
  {
    id: 'auto-m2',
    label: 'Auto-scaled per ruleset (−2 pts)',
    mode: 'auto',
    autoOffset: -2,
  },
  {
    id: 'auto-p2',
    label: 'Auto-scaled per ruleset (+2 pts)',
    mode: 'auto',
    autoOffset: 2,
  },
];

export const BUILTIN_LADDER_IDS: ReadonlySet<string> = new Set(
  BUILTIN_TARGET_LADDERS.map((l) => l.id),
);

export const DEFAULT_SWEEP_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-22T00:22:00.000Z',
  updatedBy: 'initial-4board-default',
  axes: {
    board: ['open', 'pm18', 'pm9'],
    turn_order: ['choice'],
    hazards: ['physical-only'],
    void_rule: ['optional-swap', 'auto-replace'],
    hazard_move: ['stop', 'ricochet-walls-stop-void', 'ricochet'],
    luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    sanctuary_slot: ['none', 'know-how', 'deviance'],
    sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-only'],
    know_how_override: ['remove-only', 'remove-and-draw'],
    command: ['pos5', 'canon5', 'hijack3'],
    deck_exhaustion: ['reshuffle'],
    move_steps: ['5'],
    power_use: ['mandatory'],
    fresh_hex: ['off'],
    goal_swap: ['blind-top'],
  },
  targetRange: { ...DEFAULT_TARGET_RANGE },
  constraints: {
    requireCoherent: true,
  },
  sampler: {
    maxCellN: 180,
    frontierAlpha: 0.55,
    openWeight: 0.8,
    batchGames: 1900,
  },
};

export interface SweepOptionMeta {
  readonly value: string;
  readonly label: string;
  readonly hint: string;
  readonly swatch?: string;
}

export type NonTargetSweepAxisKey = Exclude<keyof SweepAxes, 'target_ladders'>;

export interface SweepAxisMeta {
  readonly key: NonTargetSweepAxisKey;
  readonly group: RuleCategoryKey;
  readonly label: string;
  readonly description: string;
  readonly coreValues: readonly string[];
  readonly options: readonly SweepOptionMeta[];
}

export const SWEEP_AXIS_META: readonly SweepAxisMeta[] = [
  {
    key: 'board',
    group: 'turn',
    label: 'Board Surface',
    description: '',
    coreValues: ['open', 'pm18', 'pm9'],
    options: [
      { value: 'open', label: 'Open table', hint: 'unbounded hex grid' },
      { value: 'pm18', label: 'Play Mat · 18 loops', hint: '37 hexes · 18 rim U-turns' },
      { value: 'pm9', label: 'Play Mat · 9 loops', hint: '37 hexes · 9 alternating U-turns' },
    ],
  },
  {
    key: 'turn_order',
    group: 'turn',
    label: 'Turn Order',
    description: '',
    coreValues: ['choice'],
    options: [
      {
        value: 'choice',
        label: formatAxisValue('turn_order', 'choice'),
        hint: 'pick phase order each turn',
      },
      {
        value: 'move-first',
        label: formatAxisValue('turn_order', 'move-first'),
        hint: 'fixed sequence',
      },
      {
        value: 'play-then-move',
        label: formatAxisValue('turn_order', 'play-then-move'),
        hint: 'fixed sequence',
      },
    ],
  },
  {
    key: 'power_use',
    group: 'turn',
    label: 'Power Activation',
    description: '',
    coreValues: ['mandatory'],
    options: [
      { value: 'mandatory', label: 'Mandatory', hint: 'must activate when legal' },
      { value: 'optional', label: 'Optional', hint: 'may skip activation' },
    ],
  },
  {
    key: 'fresh_hex',
    group: 'turn',
    label: 'Fresh-Hex Scoring',
    description: '',
    coreValues: ['off'],
    options: [
      { value: 'off', label: formatAxisValue('fresh_hex', 'off'), hint: 'hexes may re-score' },
      {
        value: 'once-per-turn',
        label: formatAxisValue('fresh_hex', 'once-per-turn'),
        hint: 'max 1 score per hex/turn',
      },
      {
        value: 'exclude-turn-start',
        label: formatAxisValue('fresh_hex', 'exclude-turn-start'),
        hint: 'starting hex cannot score',
      },
    ],
  },
  {
    key: 'mid_stride_play',
    group: 'turn',
    label: 'Mid-Stride Play',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      { value: 'off', label: 'Full phase', hint: 'finish move before playing card' },
      { value: 'on', label: 'Mid-Stride Play', hint: 'play card & power mid-move' },
    ],
  },
  {
    key: 'two_player_mode',
    group: 'turn',
    label: '2P Mode',
    description: '',
    coreValues: ['standard', 'twin-explorers-sum'],
    options: [
      { value: 'standard', label: 'Standard 2P', hint: '1 pawn per player' },
      { value: 'twin-explorers-min', label: 'Twin Explorers (Min)', hint: '2 pawns · min score' },
      { value: 'twin-explorers-sum', label: 'Twin Explorers (Sum)', hint: '2 pawns · sum score' },
    ],
  },
  {
    key: 'hazards',
    group: 'hazards',
    label: 'Hazard Penalties',
    description: '',
    coreValues: ['physical-only'],
    options: (['physical-only', 'canonical', 'mismatch-only', 'all-three'] as const).map(
      (value) => ({
        value,
        label: HAZARD_PENALTY_DISPLAY[value]!.label,
        hint: HAZARD_PENALTY_DISPLAY[value]!.vector,
      }),
    ),
  },
  {
    key: 'hazard_move',
    group: 'hazards',
    label: 'Hazard Movement',
    description: '',
    coreValues: ['stop', 'ricochet-walls-stop-void', 'ricochet'],
    options: (['stop', 'ricochet-walls-stop-void', 'ricochet'] as const).map((value) => ({
      value,
      label: HAZARD_MOVE_DISPLAY[value]!.label,
      hint: HAZARD_MOVE_DISPLAY[value]!.vector,
    })),
  },
  {
    key: 'void_rule',
    group: 'void',
    label: 'Void Goal Rule',
    description: '',
    coreValues: ['optional-swap', 'auto-replace'],
    options: [
      {
        value: 'optional-swap',
        label: formatAxisValue('void_rule', 'optional-swap'),
        hint: 'may cycle goal in Void',
      },
      {
        value: 'auto-replace',
        label: formatAxisValue('void_rule', 'auto-replace'),
        hint: 'always draw a new goal',
      },
    ],
  },
  {
    key: 'goal_swap',
    group: 'void',
    label: 'Void Goal Swap Mode',
    description: '',
    coreValues: ['blind-top'],
    options: [
      {
        value: 'blind-top',
        label: formatAxisValue('goal_swap', 'blind-top'),
        hint: 'draw top goal blindly',
      },
      {
        value: 'draw2-pick1',
        label: formatAxisValue('goal_swap', 'draw2-pick1'),
        hint: 'peek 2 goals, keep 1',
      },
      {
        value: 'crossroads3',
        label: formatAxisValue('goal_swap', 'crossroads3'),
        hint: 'choose 1 of 3 goals (blind deck only)',
      },
    ],
  },
  {
    key: 'market_mode',
    group: 'void',
    label: 'Open Market',
    description: '',
    coreValues: ['blind-deck', 'open-2', 'open-3'],
    options: [
      { value: 'blind-deck', label: 'Blind deck', hint: 'draw top card blindly' },
      { value: 'open-2', label: 'Open Market (2)', hint: '2 face-up draft cards' },
      { value: 'open-3', label: 'Open Market (3)', hint: '3 face-up draft cards' },
    ],
  },
  {
    key: 'luck',
    group: 'powers',
    label: 'Luck',
    description: '',
    coreValues: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    options: [
      {
        value: 'draw3-keep3',
        label: 'Draw 3, keep 3',
        hint: 'draw 3, trim to 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'draw2-keep3',
        label: 'Draw 2, keep 3',
        hint: 'draw 2, trim to 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'replace-hand',
        label: 'Replace hand',
        hint: 'discard hand, draw 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'top-deck-power',
        label: 'Top-deck power',
        hint: 'flip top card, use either power',
        swatch: POWER_HUES.luck,
      },
    ],
  },
  {
    key: 'command',
    group: 'powers',
    label: 'Command',
    description: '',
    coreValues: ['pos5', 'canon5', 'hijack3'],
    options: [
      {
        value: 'canon5',
        label: formatAxisValue('command', 'canon5'),
        hint: 'caster picks forks · up to 5',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos5',
        label: formatAxisValue('command', 'pos5'),
        hint: 'fixed path · 5',
        swatch: POWER_HUES.command,
      },
      {
        value: 'canon3',
        label: formatAxisValue('command', 'canon3'),
        hint: 'caster picks forks · up to 3',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos3',
        label: formatAxisValue('command', 'pos3'),
        hint: 'fixed path · 3',
        swatch: POWER_HUES.command,
      },
      {
        value: 'hijack3',
        label: formatAxisValue('command', 'hijack3'),
        hint: 'move opponent 3 · caster scores',
        swatch: POWER_HUES.command,
      },
    ],
  },
  {
    key: 'sanctuary_slot',
    group: 'powers',
    label: 'Sanctuary',
    description: '',
    coreValues: ['none', 'know-how', 'luck', 'deviance'],
    options: [
      {
        value: 'none',
        label: formatAxisValue('sanctuary_slot', 'none'),
        hint: 'keep all 16 base powers',
      },
      {
        value: 'know-how',
        label: 'Replaces Know-How',
        hint: 'swap out Know-How',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'luck',
        label: 'Replaces Luck',
        hint: 'swap out Luck (clears TrimHand)',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'deviance',
        label: 'Replaces Deviance',
        hint: 'swap out Deviance',
        swatch: POWER_HUES.deviance,
      },
    ],
  },
  {
    key: 'sanctuary_mode',
    group: 'powers',
    label: 'Sanctuary Scope',
    description: '',
    coreValues: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-only'],
    options: [
      { value: 'self-only', label: SANCTUARY_MODE_DISPLAY['self-only']!, hint: 'center tile' },
      {
        value: 'perim-only',
        label: SANCTUARY_MODE_DISPLAY['perim-only']!,
        hint: '6 surrounding tiles',
      },
      {
        value: 'self-and-perim',
        label: SANCTUARY_MODE_DISPLAY['self-and-perim']!,
        hint: 'full 7-tile cluster',
      },
      {
        value: 'perim-inhab',
        label: SANCTUARY_MODE_DISPLAY['perim-inhab']!,
        hint: 'ring & pawns inside',
      },
      {
        value: 'self-or-perim',
        label: SANCTUARY_MODE_DISPLAY['self-or-perim']!,
        hint: 'pick center or ring',
      },
    ],
  },
  {
    key: 'know_how_override',
    group: 'powers',
    label: 'Know-How',
    description: '',
    coreValues: ['remove-only', 'remove-and-draw'],
    options: [
      {
        value: 'remove-only',
        label: formatAxisValue('know_how_override', 'remove-only'),
        hint: 'remove a tile, no draw',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'remove-and-draw',
        label: formatAxisValue('know_how_override', 'remove-and-draw'),
        hint: 'remove a tile and draw 1',
        swatch: POWER_HUES['know-how'],
      },
    ],
  },
  {
    key: 'side_hustle_mode',
    group: 'powers',
    label: 'Side Hustle',
    description: '',
    coreValues: ['off', 'luck-only', 'know-how-only', 'greed-only'],
    options: [
      { value: 'off', label: 'Off', hint: 'no power bonus point' },
      { value: 'luck-only', label: 'Luck (+1)', hint: '+1 pt on Luck', swatch: POWER_HUES.luck },
      {
        value: 'know-how-only',
        label: 'Know-How (+1)',
        hint: '+1 pt on Know-How',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'greed-only',
        label: 'Greed (+1)',
        hint: '+1 pt on Greed',
        swatch: POWER_HUES.greed,
      },
    ],
  },
  {
    key: 'greed_reinvention',
    group: 'powers',
    label: 'Greed Reinvention',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      { value: 'off', label: 'Standard Greed', hint: 'draw only', swatch: POWER_HUES.greed },
      {
        value: 'on',
        label: 'Greed Reinvention',
        hint: 'draw + optional goal swap',
        swatch: POWER_HUES.greed,
      },
    ],
  },
  {
    key: 'creativity_mode',
    group: 'powers',
    label: 'Creativity Source',
    description: '',
    coreValues: ['board-only'],
    options: [
      {
        value: 'board-only',
        label: 'Board only',
        hint: 'reposition board tiles',
        swatch: POWER_HUES.creativity,
      },
      {
        value: 'board-or-market',
        label: 'Board or Market',
        hint: 'requires Open Market',
        swatch: POWER_HUES.creativity,
      },
    ],
  },
  {
    key: 'faith_mode',
    group: 'powers',
    label: 'Faith Fallback',
    description: '',
    coreValues: ['own-goal-only'],
    options: [
      {
        value: 'own-goal-only',
        label: 'Own goal only',
        hint: 'standard Faith',
        swatch: POWER_HUES.faith,
      },
      {
        value: 'table-goal-fallback',
        label: 'Table fallback',
        hint: 'fallback to public goal if none on board',
        swatch: POWER_HUES.faith,
      },
    ],
  },
  {
    key: 'deck_exhaustion',
    group: 'endgame',
    label: 'Empty Deck',
    description: '',
    coreValues: ['reshuffle'],
    options: [
      {
        value: 'reshuffle',
        label: formatAxisValue('deck_exhaustion', 'reshuffle'),
        hint: 'shuffle discard into deck',
      },
      {
        value: 'no-reshuffle-sd',
        label: formatAxisValue('deck_exhaustion', 'no-reshuffle-sd'),
        hint: 'empty deck triggers endgame',
      },
    ],
  },
  {
    key: 'chapters_mode',
    group: 'endgame',
    label: 'Chapters of Life',
    description: '',
    coreValues: ['off', 'midlife-50', 'three-act-33-66'],
    options: [
      { value: 'off', label: 'Off', hint: 'single goal all game' },
      { value: 'midlife-50', label: 'Midlife (50%)', hint: '1 goal twist at 50% of target' },
      { value: 'late-twist-66', label: 'Late twist (66%)', hint: '1 goal twist at 66% of target' },
      {
        value: 'three-act-33-66',
        label: 'Three Acts (33%/66%)',
        hint: '2 goal twists at 33% and 66%',
      },
    ],
  },
  {
    key: 'last_lap_finale',
    group: 'endgame',
    label: 'Last Lap Finale',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      { value: 'off', label: 'Sudden win', hint: 'game ends immediately at target' },
      { value: 'on', label: 'Last Lap Finale', hint: 'finish equal turns in final round' },
    ],
  },
];

export type GuardrailLevel = 'ok' | 'caution' | 'heavy' | 'massive';

export interface SweepStats {
  readonly totalConfigs: number;
  readonly totalCells: number;
  readonly sanctuaryComboCount: number;
  readonly hazardVoidPairs: number;
  readonly excludedIncoherentPairs: number;
  readonly usesSanctuaryMode: boolean;
  readonly usesKnowHow: boolean;
  readonly usesGoalSwap: boolean;
  readonly usesLuck: boolean;
  readonly usesCreativityMode: boolean;
  readonly guardrail: GuardrailLevel;
  readonly validationErrors: readonly string[];
}

/**
 * Exact combinatorial mirror of `bayes_explorer.ts` grid expansion.
 */
export function computeSweepStats(config: SweepConfig): SweepStats {
  const { axes, constraints } = config;
  const errors: string[] = [];

  const usesSanctuaryMode =
    axes.sanctuary_slot.includes('know-how') ||
    axes.sanctuary_slot.includes('luck') ||
    axes.sanctuary_slot.includes('deviance');
  const usesKnowHow =
    axes.sanctuary_slot.includes('none') ||
    axes.sanctuary_slot.includes('luck') ||
    axes.sanctuary_slot.includes('deviance');
  const usesGoalSwap = axes.void_rule.includes('optional-swap');

  const moveSteps = axes.move_steps ?? ['5'];
  const powerUse = axes.power_use ?? ['mandatory'];
  const freshHex = axes.fresh_hex ?? ['off'];
  const goalSwap = axes.goal_swap ?? ['blind-top'];
  const marketMode = resolveSweepMarketMode(axes);
  const chaptersMode = resolveSweepChaptersMode(axes);
  const sideHustleMode = resolveSweepSideHustleMode(axes);
  const greedReinvention = resolveSweepGreedReinvention(axes);
  const lastLapFinale = resolveSweepLastLapFinale(axes);
  const midStridePlay = resolveSweepMidStridePlay(axes);
  const creativityMode = resolveSweepCreativityMode(axes);
  const faithMode = resolveSweepFaithMode(axes);
  const twoPlayerMode = resolveSweepTwoPlayerMode(axes);

  if (axes.board.length === 0) errors.push('Select at least 1 board.');
  if (axes.turn_order.length === 0) errors.push('Select at least 1 turn structure.');
  if (moveSteps.length === 0) errors.push('Select at least 1 move-steps value.');
  if (powerUse.length === 0) errors.push('Select at least 1 power-activation mode.');
  if (axes.hazards.length === 0) errors.push('Select at least 1 hazard profile.');
  if (axes.void_rule.length === 0) errors.push('Select at least 1 Void goal rule.');
  if (usesGoalSwap && goalSwap.length === 0) {
    errors.push('Select at least 1 Void goal swap mode when Optional goal swap is enabled.');
  }
  if (freshHex.length === 0) errors.push('Select at least 1 Fresh-hex scoring mode.');
  if (axes.hazard_move.length === 0) errors.push('Select at least 1 hazard movement rule.');
  const nonSancLucks = axes.luck.filter((l) => l !== 'sanctuary');
  const usesLuck = axes.sanctuary_slot.some((s) => s !== 'luck');
  const usesCreativityMode = marketMode.some((m) => m !== 'blind-deck');
  if (usesLuck && nonSancLucks.length === 0) {
    errors.push('Select at least 1 non-Sanctuary Luck rework.');
  }
  if (axes.sanctuary_slot.length === 0) errors.push('Select at least 1 Sanctuary slot.');
  if (usesSanctuaryMode && axes.sanctuary_mode.length === 0) {
    errors.push('Select at least 1 Sanctuary scope when Sanctuary replaces a power.');
  }
  if (usesKnowHow && axes.know_how_override.length === 0) {
    errors.push('Select at least 1 Know-How rule when Know-How remains in the deck.');
  }
  if (axes.command.length === 0) errors.push('Select at least 1 Command rule.');
  if (axes.deck_exhaustion.length === 0) errors.push('Select at least 1 empty-deck rule.');

  const tr = resolveTargetRange(config);
  if (
    !Number.isInteger(tr.min) ||
    tr.min < TARGET_RANGE_MIN_BOUND ||
    tr.min > TARGET_RANGE_MAX_BOUND
  ) {
    errors.push(
      `Minimum target must be an integer between ${TARGET_RANGE_MIN_BOUND} and ${TARGET_RANGE_MAX_BOUND}.`,
    );
  }
  if (
    !Number.isInteger(tr.max) ||
    tr.max < TARGET_RANGE_MIN_BOUND ||
    tr.max > TARGET_RANGE_MAX_BOUND
  ) {
    errors.push(
      `Maximum target must be an integer between ${TARGET_RANGE_MIN_BOUND} and ${TARGET_RANGE_MAX_BOUND}.`,
    );
  }
  if (tr.min > tr.max) {
    errors.push('Minimum point target must be less than or equal to maximum point target.');
  }

  // Exact mirror of Rust `CartesianSpace::sk_combos` (coupled Luck × Sanctuary factor):
  // - `luck` slot pairs exclusively with `luck=sanctuary` (count = sm × kh)
  // - non-`luck` slots pair exclusively with `nonSancLucks`
  let luckSanctuaryCombos = 0;
  let sanctuaryComboCount = 0;
  if (axes.sanctuary_slot.includes('none')) {
    const kh = Math.max(1, axes.know_how_override.length);
    sanctuaryComboCount += kh;
    luckSanctuaryCombos += nonSancLucks.length * kh;
  }
  if (axes.sanctuary_slot.includes('know-how')) {
    const sm = Math.max(1, axes.sanctuary_mode.length);
    sanctuaryComboCount += sm;
    luckSanctuaryCombos += nonSancLucks.length * sm;
  }
  if (axes.sanctuary_slot.includes('luck')) {
    const smkh =
      Math.max(1, axes.sanctuary_mode.length) * Math.max(1, axes.know_how_override.length);
    sanctuaryComboCount += smkh;
    luckSanctuaryCombos += smkh;
  }
  if (axes.sanctuary_slot.includes('deviance')) {
    const smkh =
      Math.max(1, axes.sanctuary_mode.length) * Math.max(1, axes.know_how_override.length);
    sanctuaryComboCount += smkh;
    luckSanctuaryCombos += nonSancLucks.length * smkh;
  }

  let hazardVoidPairs = 0;
  let excludedIncoherentPairs = 0;
  const effectiveGoalSwaps = goalSwap.length > 0 ? goalSwap : ['blind-top'];
  for (const h of axes.hazards) {
    for (const vr of axes.void_rule) {
      const gsList = vr === 'optional-swap' ? effectiveGoalSwaps : ['blind-top'];
      if (constraints.requireCoherent && vr === 'optional-swap' && ZERO_PT_VOID_HAZARDS.has(h)) {
        excludedIncoherentPairs += gsList.length;
        continue;
      }
      for (const gs of gsList) {
        for (const mkt of marketMode) {
          if (mkt !== 'blind-deck' && gs === 'crossroads3') {
            excludedIncoherentPairs += 1;
            continue;
          }
          const crCount = mkt === 'blind-deck' ? 1 : creativityMode.length;
          hazardVoidPairs += crCount;
        }
      }
    }
  }
  if (axes.hazards.length > 0 && axes.void_rule.length > 0 && hazardVoidPairs === 0) {
    errors.push(
      'All selected Hazard × Void × Market combinations are incoherent. Enable Auto-replace, Draw-2-pick-1, or Blind Deck.',
    );
  }

  const totalConfigs =
    axes.board.length *
    axes.turn_order.length *
    hazardVoidPairs *
    axes.hazard_move.length *
    luckSanctuaryCombos *
    axes.command.length *
    axes.deck_exhaustion.length *
    moveSteps.length *
    powerUse.length *
    freshHex.length *
    chaptersMode.length *
    sideHustleMode.length *
    greedReinvention.length *
    lastLapFinale.length *
    midStridePlay.length *
    faithMode.length *
    twoPlayerMode.length;

  const totalCells = totalConfigs * 4;

  let guardrail: GuardrailLevel = 'ok';
  if (totalConfigs > LAZY_SURROGATE_THRESHOLD) {
    guardrail = 'massive';
  } else if (totalConfigs > WARN_ORANGE_CONFIGS) {
    guardrail = 'heavy';
  } else if (totalConfigs > WARN_YELLOW_CONFIGS) {
    guardrail = 'caution';
  }

  return {
    totalConfigs,
    totalCells,
    sanctuaryComboCount,
    hazardVoidPairs,
    excludedIncoherentPairs,
    usesSanctuaryMode,
    usesKnowHow,
    usesGoalSwap,
    usesLuck,
    usesCreativityMode,
    guardrail,
    validationErrors: errors,
  };
}

export function formatDurationCompact(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '—';
  if (seconds < 60) return '<1m';
  const minutes = seconds / 60;
  if (minutes < 60) return `${Math.round(minutes)}m`;
  const hours = minutes / 60;
  if (hours < 24) return `${hours.toFixed(1)}h`;
  const days = hours / 24;
  if (days < 14) return `${days.toFixed(1)}d`;
  return `${Math.round(days)}d`;
}

export interface CoverageTimeline {
  readonly gamesPerSec: number;
  readonly usingFallbackRate: boolean;
  readonly roughMap: string;
  readonly solidConf: string;
  readonly fullCap: string;
}

export function estimateCoverageTimeline(
  totalConfigs: number,
  maxCellN: number,
  liveGamesPerSec?: number | null,
): CoverageTimeline {
  const validLive =
    typeof liveGamesPerSec === 'number' &&
    Number.isFinite(liveGamesPerSec) &&
    liveGamesPerSec > 0.2;
  const rate = validLive ? liveGamesPerSec : DEFAULT_GAMES_PER_SEC;
  const totalCells = totalConfigs * 4;
  return {
    gamesPerSec: rate,
    usingFallbackRate: !validLive,
    roughMap: formatDurationCompact((totalCells * 12) / rate),
    solidConf: formatDurationCompact((totalCells * 36) / rate),
    fullCap: formatDurationCompact((totalCells * maxCellN) / rate),
  };
}

export function computeBoardWeightSplit(
  boards: readonly string[],
  openWeight: number,
): readonly { readonly board: string; readonly pct: number }[] {
  if (boards.length === 0) return [];
  if (boards.length === 1) return [{ board: boards[0]!, pct: 100 }];
  const hasOpen = boards.includes('open');
  const playmats = boards.filter((b) => b !== 'open');
  if (!hasOpen || playmats.length === 0) {
    const eq = 100 / boards.length;
    return boards.map((board) => ({ board, pct: eq }));
  }
  const openPct = openWeight * 100;
  const pmPct = (100 - openPct) / playmats.length;
  return boards.map((board) => ({
    board,
    pct: board === 'open' ? openPct : pmPct,
  }));
}

export function clampTargetPoint(n: number): number {
  if (!Number.isFinite(n)) return 18;
  return Math.max(7, Math.min(36, Math.round(n)));
}

export function makeCustomLadder(
  raw: { '2': number; '3': number; '4': number; '5': number; '6': number },
  customNote?: string,
): TargetLadder {
  const targets = {
    '2': clampTargetPoint(raw['2']),
    '3': clampTargetPoint(raw['3']),
    '4': clampTargetPoint(raw['4']),
    '5': clampTargetPoint(raw['5']),
    '6': clampTargetPoint(raw['6']),
  };
  const id = `2p${targets['2']}-3p${targets['3']}-4p${targets['4']}-5p${targets['5']}-6p${targets['6']}`;
  const note = customNote?.trim();
  const baseLabel = `${targets['2']} / ${targets['3']} / ${targets['4']} / ${targets['5']} / ${targets['6']}`;
  return {
    id,
    label: note ? `${baseLabel} (${note})` : `${baseLabel} (custom)`,
    mode: 'fixed',
    targets,
  };
}

export interface SweepPreset {
  readonly id: string;
  readonly label: string;
  readonly description: string;
  readonly apply: (current: SweepConfig) => SweepConfig;
}

export const SWEEP_PRESETS: readonly SweepPreset[] = [
  {
    id: 'core-3board',
    label: '3-Board Core',
    description: 'Baseline 3-board search across Open Table and Play Mat 18/9 loops (10–30 pts).',
    apply: (current) => ({
      ...current,
      axes: { ...DEFAULT_SWEEP_CONFIG.axes },
      targetRange: { ...DEFAULT_TARGET_RANGE },
      constraints: { requireCoherent: true },
    }),
  },
  {
    id: 'broad-discovery',
    label: 'Broad Discovery',
    description:
      'Adds Canonical & Mismatch-only hazards, Move-first, self-or-perim Sanctuary, and auto-optimized 10–30 pt targets.',
    apply: (current) => ({
      ...current,
      axes: {
        board: ['open', 'pm18', 'pm9'],
        turn_order: ['choice', 'move-first'],
        hazards: ['physical-only', 'canonical', 'mismatch-only'],
        void_rule: ['optional-swap', 'auto-replace'],
        hazard_move: ['stop', 'ricochet-walls-stop-void'],
        luck: ['draw3-keep3', 'draw2-keep3'],
        sanctuary_slot: ['none', 'know-how', 'deviance'],
        sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-or-perim'],
        know_how_override: ['remove-only', 'remove-and-draw'],
        command: ['canon5', 'pos5', 'hijack3'],
        deck_exhaustion: ['reshuffle'],
        move_steps: ['5'],
        power_use: ['mandatory'],
        fresh_hex: ['off'],
        goal_swap: ['blind-top'],
      },
      targetRange: { ...DEFAULT_TARGET_RANGE },
      constraints: { requireCoherent: true },
    }),
  },
  {
    id: 'all-hazards-targets',
    label: 'All Hazards & Wide Targets',
    description:
      'Explores all 4 hazard profiles across all 3 boards with a wider 8–36 pt target range.',
    apply: (current) => ({
      ...current,
      axes: {
        board: ['open', 'pm18', 'pm9'],
        turn_order: ['choice'],
        hazards: [...SWEEP_HAZARD_VALUES],
        void_rule: ['optional-swap', 'auto-replace'],
        hazard_move: ['stop', 'ricochet-walls-stop-void'],
        luck: ['draw3-keep3', 'draw2-keep3'],
        sanctuary_slot: ['none', 'know-how', 'deviance'],
        sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim'],
        know_how_override: ['remove-only', 'remove-and-draw'],
        command: ['canon5', 'pos5', 'hijack3'],
        deck_exhaustion: ['reshuffle'],
        move_steps: ['5'],
        power_use: ['mandatory'],
        fresh_hex: ['off'],
        goal_swap: ['blind-top'],
      },
      targetRange: { min: 8, max: 36, coarseStep: 3 },
      constraints: { requireCoherent: true },
    }),
  },
];

export function sweepConfigDraftEqual(a: SweepConfig, b: SweepConfig): boolean {
  const norm = (c: SweepConfig) =>
    JSON.stringify({
      axes: {
        board: [...c.axes.board].toSorted(),
        turn_order: [...c.axes.turn_order].toSorted(),
        hazards: [...c.axes.hazards].toSorted(),
        void_rule: [...c.axes.void_rule].toSorted(),
        hazard_move: [...c.axes.hazard_move].toSorted(),
        luck: [...c.axes.luck].toSorted(),
        sanctuary_slot: [...c.axes.sanctuary_slot].toSorted(),
        sanctuary_mode: [...c.axes.sanctuary_mode].toSorted(),
        know_how_override: [...c.axes.know_how_override].toSorted(),
        command: [...c.axes.command].toSorted(),
        deck_exhaustion: [...c.axes.deck_exhaustion].toSorted(),
        move_steps: [...resolveSweepMoveSteps(c.axes)].toSorted(),
        power_use: [...resolveSweepPowerUse(c.axes)].toSorted(),
        fresh_hex: [...resolveSweepFreshHex(c.axes)].toSorted(),
        goal_swap: [...resolveSweepGoalSwap(c.axes)].toSorted(),
        market_mode: [...resolveSweepMarketMode(c.axes)].toSorted(),
        chapters_mode: [...resolveSweepChaptersMode(c.axes)].toSorted(),
        side_hustle_mode: [...resolveSweepSideHustleMode(c.axes)].toSorted(),
        greed_reinvention: [...resolveSweepGreedReinvention(c.axes)].toSorted(),
        last_lap_finale: [...resolveSweepLastLapFinale(c.axes)].toSorted(),
        mid_stride_play: [...resolveSweepMidStridePlay(c.axes)].toSorted(),
        creativity_mode: [...resolveSweepCreativityMode(c.axes)].toSorted(),
        faith_mode: [...resolveSweepFaithMode(c.axes)].toSorted(),
        two_player_mode: [...resolveSweepTwoPlayerMode(c.axes)].toSorted(),
      },
      targetRange: resolveTargetRange(c),
      constraints: c.constraints,
      sampler: c.sampler,
    });
  return norm(a) === norm(b);
}
