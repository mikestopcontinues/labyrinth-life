import {
  AXIS_BY_SWEEP_KEY,
  AXIS_CATALOG,
  HUE_PAIRED_ORDER,
  type AxisSpec,
  type SweepAxisGroup,
  type SweepAxisKey,
} from '@lablife/contract';

export const POWER_HUES: Record<string, string> = Object.fromEntries(
  HUE_PAIRED_ORDER.map((power) => [power, `var(--pow-${power})`]),
);

export const PLAYER_COUNT_COLORS: Record<number, string> = {
  2: 'var(--pcount-2)',
  3: 'var(--pcount-3)',
  4: 'var(--pcount-4)',
  5: 'var(--pcount-5)',
  6: 'var(--pcount-6)',
};

export type RuleCategoryKey = SweepAxisGroup;

export type EditableAxisKey = SweepAxisKey | 'move_steps' | 'target_offset';

export interface AxisDescriptor {
  readonly key: EditableAxisKey;
  readonly label: string;
  readonly shortLabel: string;
  readonly group: RuleCategoryKey;
  readonly description: string;
  readonly powerSwatch?: (value: string) => string | null;
}

const SWEEP_GROUP_HEADERS: readonly { readonly key: RuleCategoryKey; readonly label: string }[] = [
  { key: 'turn', label: 'Board & Turn' },
  { key: 'hazards', label: 'Hazards' },
  { key: 'void', label: 'Void & Market' },
  { key: 'powers', label: 'Powers' },
  { key: 'endgame', label: 'Endgame' },
];

const isSweepAxisKey = (key: string): key is SweepAxisKey =>
  Object.prototype.hasOwnProperty.call(AXIS_BY_SWEEP_KEY, key);

const axesByGroup = (group: RuleCategoryKey): readonly AxisSpec[] =>
  AXIS_CATALOG.axes.filter((axis) => axis.sweepGroup === group);

function buildPowerSwatch(axis: AxisSpec): ((value: string) => string | null) | undefined {
  const axisSwatch = axis.powerSwatch;
  if (axisSwatch) {
    return () => POWER_HUES[axisSwatch] ?? null;
  }
  if (axis.options.some((opt) => opt.powerSwatch !== undefined)) {
    return (value: string) => {
      const sw = axis.options.find((opt) => opt.value === value)?.powerSwatch;
      return sw ? (POWER_HUES[sw] ?? null) : null;
    };
  }
  return undefined;
}

export const RULE_CATEGORIES: readonly {
  readonly key: RuleCategoryKey;
  readonly label: string;
  readonly axes: readonly EditableAxisKey[];
}[] = SWEEP_GROUP_HEADERS.map(({ key, label }) => {
  const keys: EditableAxisKey[] = axesByGroup(key)
    .map((axis) => axis.sweepKey)
    .filter(isSweepAxisKey);
  if (key === 'endgame') {
    keys.push('target_offset');
  }
  return { key, label, axes: keys };
});

export const EDITABLE_AXES: readonly AxisDescriptor[] = SWEEP_GROUP_HEADERS.flatMap(({ key }) => {
  const descriptors: AxisDescriptor[] = [];
  for (const axis of axesByGroup(key)) {
    if (!isSweepAxisKey(axis.sweepKey)) continue;
    const powerSwatch = buildPowerSwatch(axis);
    descriptors.push({
      key: axis.sweepKey,
      label: axis.label,
      shortLabel: axis.shortLabel,
      group: axis.sweepGroup,
      description: axis.description,
      ...(powerSwatch ? { powerSwatch } : {}),
    });
  }
  if (key === 'turn') {
    descriptors.push({
      key: 'move_steps',
      label: 'Move steps',
      shortLabel: 'Steps',
      group: 'turn',
      description: 'Base steps per Move action (and Gusto move steps): fixed at 5.',
    });
  } else if (key === 'endgame') {
    descriptors.push({
      key: 'target_offset',
      label: 'Point targets',
      shortLabel: 'Targets',
      group: 'endgame',
      description: 'Point target curve by player count (2P–5P).',
    });
  }
  return descriptors;
});

export const BOARD_OPTIONS: readonly { readonly value: string; readonly label: string }[] =
  AXIS_BY_SWEEP_KEY.board.options.map((opt) => ({ value: opt.value, label: opt.label }));

const KEEP_NON_SWEEP_IN_CANONICAL: ReadonlySet<string> = new Set([
  'sanctuary_mode',
  'know_how_override',
]);

const canonicalValuesFor = (key: SweepAxisKey): readonly string[] =>
  AXIS_BY_SWEEP_KEY[key].options
    .filter((opt) => opt.inSweep || KEEP_NON_SWEEP_IN_CANONICAL.has(key))
    .map((opt) => opt.value);

export const CANONICAL_AXIS_VALUES: Record<EditableAxisKey, readonly string[]> = {
  board: canonicalValuesFor('board'),
  turn_order: canonicalValuesFor('turn_order'),
  move_steps: ['5'],
  power_use: canonicalValuesFor('power_use'),
  hazards: canonicalValuesFor('hazards'),
  void_rule: canonicalValuesFor('void_rule'),
  goal_swap: canonicalValuesFor('goal_swap'),
  fresh_hex: canonicalValuesFor('fresh_hex'),
  hazard_move: canonicalValuesFor('hazard_move'),
  luck: canonicalValuesFor('luck'),
  sanctuary_slot: canonicalValuesFor('sanctuary_slot'),
  sanctuary_mode: canonicalValuesFor('sanctuary_mode'),
  command: canonicalValuesFor('command'),
  know_how_override: canonicalValuesFor('know_how_override'),
  deck_exhaustion: canonicalValuesFor('deck_exhaustion'),
  market_mode: canonicalValuesFor('market_mode'),
  chapters_mode: canonicalValuesFor('chapters_mode'),
  side_hustle_mode: canonicalValuesFor('side_hustle_mode'),
  greed_reinvention: canonicalValuesFor('greed_reinvention'),
  last_lap_finale: canonicalValuesFor('last_lap_finale'),
  mid_stride_play: canonicalValuesFor('mid_stride_play'),
  creativity_mode: canonicalValuesFor('creativity_mode'),
  faith_mode: canonicalValuesFor('faith_mode'),
  two_player_mode: canonicalValuesFor('two_player_mode'),
  target_offset: ['0'],
};
