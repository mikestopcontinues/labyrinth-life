import * as v from 'valibot';
import { POWER_HUES } from './ruleset';

export const SWEEP_BOARD_VALUES = ['open', 'pm18', 'pm9', 'pm0'] as const;
export const SWEEP_TURN_ORDER_VALUES = [
  'choice',
  'move-first',
  'play-move-power',
  'play-then-move',
] as const;
export const SWEEP_MOVE_STEPS_VALUES = ['5', '6', '7'] as const;
export const SWEEP_POWER_USE_VALUES = ['mandatory', 'optional'] as const;
export const SWEEP_HAZARD_VALUES = [
  'physical-only',
  'canonical',
  'mismatch-only',
  'dead-end-only',
  'void-only',
  'mismatch-void',
  'all-three',
  'zero-stakes',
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
] as const;
export const SWEEP_SANCTUARY_SLOT_VALUES = ['none', 'know-how', 'deviance'] as const;
export const SWEEP_SANCTUARY_MODE_VALUES = [
  'perim-only',
  'perim-inhab',
  'self-and-perim',
  'self-only',
  'self-or-perim',
] as const;
export const SWEEP_KNOW_HOW_VALUES = ['remove-only', 'remove-and-draw'] as const;
export const SWEEP_COMMAND_VALUES = [
  'canon5',
  'pos5',
  'target5',
  'target-pos5',
  'canon3',
  'pos3',
  'target3',
  'target-pos3',
  'hijack4',
  'hijack3',
] as const;
export const SWEEP_DECK_EXHAUSTION_VALUES = ['reshuffle', 'no-reshuffle-sd'] as const;

export const ZERO_PT_VOID_HAZARDS: ReadonlySet<string> = new Set([
  'canonical',
  'mismatch-only',
  'dead-end-only',
  'zero-stakes',
]);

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
  luck: v.pipe(v.array(v.picklist(SWEEP_LUCK_VALUES)), v.minLength(1)),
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
});

export type SweepAxes = v.InferOutput<typeof SweepAxesSchema>;

export function resolveSweepMoveSteps(axes: Pick<SweepAxes, 'move_steps'>): readonly string[] {
  return axes.move_steps && axes.move_steps.length > 0 ? axes.move_steps : ['5'];
}

export function resolveSweepPowerUse(axes: Pick<SweepAxes, 'power_use'>): readonly string[] {
  return axes.power_use && axes.power_use.length > 0 ? axes.power_use : ['mandatory'];
}

export function resolveSweepFreshHex(axes: Pick<SweepAxes, 'fresh_hex'>): readonly string[] {
  return axes.fresh_hex && axes.fresh_hex.length > 0 ? axes.fresh_hex : ['off'];
}

export function resolveSweepGoalSwap(axes: Pick<SweepAxes, 'goal_swap'>): readonly string[] {
  return axes.goal_swap && axes.goal_swap.length > 0 ? axes.goal_swap : ['blind-top'];
}

export const SweepSamplerSchema = v.object({
  maxCellN: v.pipe(v.number(), v.integer(), v.minValue(12), v.maxValue(360)),
  frontierAlpha: v.pipe(v.number(), v.minValue(0), v.maxValue(1)),
  openWeight: v.pipe(v.number(), v.minValue(0.1), v.maxValue(0.9)),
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
    board: ['open', 'pm18', 'pm9', 'pm0'],
    turn_order: ['choice'],
    hazards: ['physical-only'],
    void_rule: ['optional-swap', 'auto-replace'],
    hazard_move: ['stop', 'ricochet-walls-stop-void', 'ricochet'],
    luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    sanctuary_slot: ['none', 'know-how', 'deviance'],
    sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-only'],
    know_how_override: ['remove-only', 'remove-and-draw'],
    command: ['target5', 'pos5', 'canon5'],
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
    openWeight: 0.52,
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
  readonly group: 'structure' | 'hazards' | 'powers' | 'pacing';
  readonly label: string;
  readonly description: string;
  readonly coreValues: readonly string[];
  readonly options: readonly SweepOptionMeta[];
}

export const SWEEP_AXIS_META: readonly SweepAxisMeta[] = [
  {
    key: 'board',
    group: 'structure',
    label: 'Board Surface',
    description: 'Open unbounded tabletop vs. 37-hex Play Mat with 18, 9, or 0 rim U-turn loops.',
    coreValues: ['open', 'pm18', 'pm9', 'pm0'],
    options: [
      { value: 'open', label: 'Open table', hint: 'unbounded hex sprawl' },
      { value: 'pm18', label: 'Play Mat · 18 loops', hint: '37-hex mat · full rim loops' },
      { value: 'pm9', label: 'Play Mat · 9 loops', hint: '37-hex mat · alternating rim' },
      { value: 'pm0', label: 'Play Mat · 0 loops', hint: '37-hex mat · hard border walls' },
    ],
  },
  {
    key: 'turn_order',
    group: 'structure',
    label: 'Turn Structure',
    description: 'Whether players pick phase order each turn or follow a fixed sequence.',
    coreValues: ['choice'],
    options: [
      { value: 'choice', label: 'Choice per turn', hint: 'pick Play / Move / Power order' },
      { value: 'move-first', label: 'Move first', hint: 'fixed Move → Play → Power' },
      { value: 'play-move-power', label: 'Play · Move · Power', hint: 'classic fixed sequence' },
      { value: 'play-then-move', label: 'Play · Power · Move', hint: 'fixed Play → Power → Move' },
    ],
  },
  {
    key: 'move_steps',
    group: 'structure',
    label: 'Move Steps',
    description: 'Steps per Move action (also sets Gusto movement steps).',
    coreValues: ['5'],
    options: [
      { value: '5', label: '5 steps', hint: 'canonical base movement' },
      { value: '6', label: '6 steps', hint: 'wider board reach' },
      { value: '7', label: '7 steps', hint: 'long sprint reach' },
    ],
  },
  {
    key: 'power_use',
    group: 'structure',
    label: 'Power Activation',
    description: 'Whether activating a card power each turn is mandatory or optional.',
    coreValues: ['mandatory'],
    options: [
      { value: 'mandatory', label: 'Mandatory', hint: 'must use an active power when legal' },
      { value: 'optional', label: 'Optional', hint: 'may decline power (DeclinePower)' },
    ],
  },
  {
    key: 'hazards',
    group: 'hazards',
    label: 'Hazard Penalties',
    description: 'Which hazards cost −1 point (symbol mismatch / dead-end wall / Void).',
    coreValues: ['physical-only'],
    options: [
      { value: 'physical-only', label: 'Physical-only', hint: '0 / −1 / −1 · walls & Void' },
      { value: 'canonical', label: 'Canonical', hint: '−1 / −1 / 0 · mismatch & walls' },
      { value: 'mismatch-only', label: 'Mismatch-only', hint: '−1 / 0 / 0 · symbols only' },
      { value: 'dead-end-only', label: 'Dead-end-only', hint: '0 / −1 / 0 · walls only' },
      { value: 'void-only', label: 'Void-only', hint: '0 / 0 / −1 · Void only' },
      { value: 'mismatch-void', label: 'Mismatch + Void', hint: '−1 / 0 / −1 · open walls' },
      { value: 'all-three', label: 'All three', hint: '−1 / −1 / −1 · harsh stakes' },
      { value: 'zero-stakes', label: 'Zero stakes', hint: '0 / 0 / 0 · no point loss' },
    ],
  },
  {
    key: 'void_rule',
    group: 'hazards',
    label: 'Void Goal Rule',
    description: 'What happens to your Goal card when stepping into a Void.',
    coreValues: ['optional-swap', 'auto-replace'],
    options: [
      { value: 'optional-swap', label: 'Optional goal swap', hint: 'choose whether to cycle goal' },
      { value: 'auto-replace', label: 'Auto-replace goal', hint: 'always draw a fresh goal' },
    ],
  },
  {
    key: 'goal_swap',
    group: 'hazards',
    label: 'Void Goal Swap Mode',
    description:
      'Applies only when Void = Optional goal swap (collapses to Blind top under Auto-replace).',
    coreValues: ['blind-top'],
    options: [
      { value: 'blind-top', label: 'Blind top (1)', hint: 'swap for top deck goal blindly' },
      { value: 'draw2-pick1', label: 'Draw 2, pick 1', hint: 'peek 2 goals, keep 1' },
      { value: 'crossroads3', label: 'Crossroads (3)', hint: 'choose 1 of 3 goal options' },
    ],
  },
  {
    key: 'fresh_hex',
    group: 'hazards',
    label: 'Fresh-Hex Scoring',
    description: 'Limits re-scoring the same hex during a turn to reward wider map routing.',
    coreValues: ['off'],
    options: [
      { value: 'off', label: 'Off', hint: 'same hex can score repeatedly' },
      { value: 'once-per-turn', label: 'Once per turn', hint: 'each hex scores at most once/turn' },
      {
        value: 'exclude-turn-start',
        label: 'Exclude turn start',
        hint: 'cannot score the hex you started on',
      },
    ],
  },
  {
    key: 'hazard_move',
    group: 'hazards',
    label: 'Hazard Movement',
    description: 'How movement resolves when hitting a dead-end wall or Void.',
    coreValues: ['stop', 'ricochet-walls-stop-void', 'ricochet'],
    options: [
      { value: 'stop', label: 'Stop on hazard', hint: 'movement ends on impact' },
      {
        value: 'ricochet-walls-stop-void',
        label: 'Bounce walls · stop Void',
        hint: 'rebound off walls, halt in Void',
      },
      { value: 'ricochet', label: 'Ricochet all', hint: 'rebound off both walls & Void' },
    ],
  },
  {
    key: 'luck',
    group: 'powers',
    label: 'Luck Rework',
    description: 'Card draw and 3-card hand trim rule for the Luck power.',
    coreValues: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    options: [
      {
        value: 'draw3-keep3',
        label: 'Draw 3, keep 3',
        hint: 'deep filter',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'draw2-keep3',
        label: 'Draw 2, keep 3',
        hint: 'moderate filter',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'replace-hand',
        label: 'Replace hand',
        hint: 'full 3-card redraw',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'top-deck-power',
        label: 'Top-deck power',
        hint: 'flip top card & use either power',
        swatch: POWER_HUES.luck,
      },
    ],
  },
  {
    key: 'sanctuary_slot',
    group: 'powers',
    label: 'Sanctuary Slot',
    description: 'Which power Sanctuary replaces (or omit Sanctuary altogether).',
    coreValues: ['none', 'know-how', 'deviance'],
    options: [
      { value: 'none', label: 'None', hint: 'all 16 original powers' },
      {
        value: 'know-how',
        label: 'Replaces Know-How',
        hint: 'Sanctuary in Know-How slot',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'deviance',
        label: 'Replaces Deviance',
        hint: 'Sanctuary in Deviance slot',
        swatch: POWER_HUES.deviance,
      },
    ],
  },
  {
    key: 'sanctuary_mode',
    group: 'powers',
    label: 'Sanctuary Scope',
    description: 'What Sanctuary protects when it replaces Know-How or Deviance.',
    coreValues: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-only'],
    options: [
      { value: 'perim-only', label: 'Perimeter only', hint: 'shields 6 surrounding tiles' },
      { value: 'perim-inhab', label: 'Perimeter + players', hint: 'shields ring & pawns inside' },
      { value: 'self-and-perim', label: 'Self + perimeter', hint: 'shields full 7-tile cluster' },
      { value: 'self-only', label: 'Self only', hint: 'shields only center tile' },
      { value: 'self-or-perim', label: 'Self or perimeter', hint: 'pick center or ring' },
    ],
  },
  {
    key: 'know_how_override',
    group: 'powers',
    label: 'Know-How Rule',
    description: 'Applies whenever Know-How stays in the deck (Sanctuary = None or Deviance).',
    coreValues: ['remove-only', 'remove-and-draw'],
    options: [
      {
        value: 'remove-only',
        label: 'Remove only',
        hint: 'remove a card without redraw',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'remove-and-draw',
        label: 'Remove & draw',
        hint: 'remove a card and draw 1',
        swatch: POWER_HUES['know-how'],
      },
    ],
  },
  {
    key: 'command',
    group: 'powers',
    label: 'Command Rule',
    description: 'Who picks forks and how far Command can push another player.',
    coreValues: ['target5', 'pos5', 'canon5'],
    options: [
      {
        value: 'canon5',
        label: 'Canonical (5)',
        hint: 'caster picks · up to 5 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos5',
        label: 'Positional (5)',
        hint: 'caster picks · fixed path · 5',
        swatch: POWER_HUES.command,
      },
      {
        value: 'target5',
        label: 'Target picks (5)',
        hint: 'pushed player picks forks · 5',
        swatch: POWER_HUES.command,
      },
      {
        value: 'target-pos5',
        label: 'Target positional (5)',
        hint: 'target picks · fixed path · 5',
        swatch: POWER_HUES.command,
      },
      {
        value: 'canon3',
        label: 'Canonical (3)',
        hint: 'caster picks · up to 3 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos3',
        label: 'Positional (3)',
        hint: 'caster picks · fixed path · 3',
        swatch: POWER_HUES.command,
      },
      {
        value: 'target3',
        label: 'Target picks (3)',
        hint: 'pushed player picks forks · 3',
        swatch: POWER_HUES.command,
      },
      {
        value: 'target-pos3',
        label: 'Target positional (3)',
        hint: 'target picks · fixed path · 3',
        swatch: POWER_HUES.command,
      },
      {
        value: 'hijack4',
        label: 'Hijack walk (4)',
        hint: 'move opponent 4 · YOU score walk',
        swatch: POWER_HUES.command,
      },
      {
        value: 'hijack3',
        label: 'Hijack walk (3)',
        hint: 'move opponent 3 · YOU score walk',
        swatch: POWER_HUES.command,
      },
    ],
  },
  {
    key: 'deck_exhaustion',
    group: 'pacing',
    label: 'Empty Deck Rule',
    description: 'What happens when the 120-card draw pile runs dry.',
    coreValues: ['reshuffle'],
    options: [
      { value: 'reshuffle', label: 'Reshuffle discard', hint: 'shuffle discard into new deck' },
      {
        value: 'no-reshuffle-sd',
        label: 'No reshuffle (SD)',
        hint: 'triggers Sudden Death endgame',
      },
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
    axes.sanctuary_slot.includes('know-how') || axes.sanctuary_slot.includes('deviance');
  const usesKnowHow =
    axes.sanctuary_slot.includes('none') || axes.sanctuary_slot.includes('deviance');
  const usesGoalSwap = axes.void_rule.includes('optional-swap');

  const moveSteps = axes.move_steps ?? ['5'];
  const powerUse = axes.power_use ?? ['mandatory'];
  const freshHex = axes.fresh_hex ?? ['off'];
  const goalSwap = axes.goal_swap ?? ['blind-top'];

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
  if (axes.luck.length === 0) errors.push('Select at least 1 Luck rework.');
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

  let sanctuaryComboCount = 0;
  if (axes.sanctuary_slot.includes('none')) {
    sanctuaryComboCount += Math.max(1, axes.know_how_override.length);
  }
  if (axes.sanctuary_slot.includes('know-how')) {
    sanctuaryComboCount += Math.max(1, axes.sanctuary_mode.length);
  }
  if (axes.sanctuary_slot.includes('deviance')) {
    sanctuaryComboCount +=
      Math.max(1, axes.sanctuary_mode.length) * Math.max(1, axes.know_how_override.length);
  }

  let hazardVoidPairs = 0;
  let excludedIncoherentPairs = 0;
  const effectiveGoalSwaps = goalSwap.length > 0 ? goalSwap : ['blind-top'];
  for (const h of axes.hazards) {
    for (const vr of axes.void_rule) {
      if (constraints.requireCoherent && vr === 'optional-swap' && ZERO_PT_VOID_HAZARDS.has(h)) {
        excludedIncoherentPairs += effectiveGoalSwaps.length;
        continue;
      }
      hazardVoidPairs += vr === 'optional-swap' ? effectiveGoalSwaps.length : 1;
    }
  }
  if (axes.hazards.length > 0 && axes.void_rule.length > 0 && hazardVoidPairs === 0) {
    errors.push(
      'All selected Hazard × Void combinations are incoherent (0-pt Void + optional swap). Enable Auto-replace goal or pick a Void-penalty hazard.',
    );
  }

  const totalConfigs =
    axes.board.length *
    axes.turn_order.length *
    hazardVoidPairs *
    axes.hazard_move.length *
    axes.luck.length *
    sanctuaryComboCount *
    axes.command.length *
    axes.deck_exhaustion.length *
    moveSteps.length *
    powerUse.length *
    freshHex.length;

  const totalCells = totalConfigs * 5;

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
  const totalCells = totalConfigs * 5;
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
    id: 'core-4board',
    label: '4-Board Core',
    description: 'Baseline 4-board search across Open Table and Play Mat 18/9/0 loops (10–30 pts).',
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
      'Adds Canonical & Dead-end hazards, Move-first, self-or-perim Sanctuary, and auto-optimized 10–30 pt targets.',
    apply: (current) => ({
      ...current,
      axes: {
        board: ['open', 'pm18', 'pm9', 'pm0'],
        turn_order: ['choice', 'move-first'],
        hazards: ['physical-only', 'canonical', 'dead-end-only'],
        void_rule: ['optional-swap', 'auto-replace'],
        hazard_move: ['stop', 'ricochet-walls-stop-void'],
        luck: ['draw3-keep3', 'draw2-keep3'],
        sanctuary_slot: ['none', 'know-how', 'deviance'],
        sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-or-perim'],
        know_how_override: ['remove-only', 'remove-and-draw'],
        command: ['canon5', 'target5'],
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
      'Explores all 8 hazard profiles across all 4 boards with a wider 8–36 pt target range.',
    apply: (current) => ({
      ...current,
      axes: {
        board: ['open', 'pm18', 'pm9', 'pm0'],
        turn_order: ['choice'],
        hazards: [...SWEEP_HAZARD_VALUES],
        void_rule: ['optional-swap', 'auto-replace'],
        hazard_move: ['stop', 'ricochet-walls-stop-void'],
        luck: ['draw3-keep3', 'draw2-keep3'],
        sanctuary_slot: ['none', 'know-how', 'deviance'],
        sanctuary_mode: ['perim-only', 'perim-inhab', 'self-and-perim'],
        know_how_override: ['remove-only', 'remove-and-draw'],
        command: ['canon5', 'target5'],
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
      },
      targetRange: resolveTargetRange(c),
      constraints: c.constraints,
      sampler: c.sampler,
    });
  return norm(a) === norm(b);
}
