import {
  AXIS_BY_SHORT_KEY,
  AXIS_CATALOG,
  COMPACT_AXIS_SHORT_KEYS,
  normalizeAxisOption,
  SWEEP_AXIS_OPTION_VALUES,
  type CompactAxisShortKey,
} from './axes';
import {
  CANONICAL_ACTIVE_SANCTUARY_SCOPE,
  CANONICAL_NON_SANCTUARY_LUCK,
  CANONICAL_NON_SANCTUARY_PHILOSOPHY,
} from './coherence';
import type {
  AxisId,
  BoardTopology,
  ChaptersMode,
  CharmMode,
  CommandMode,
  DefenseSlot,
  FreshHexMode,
  GoalSwapMode,
  HazardMoveMode,
  LuckMode,
  PhilosophyMode,
  Power,
  RulesetSpec,
  SanctuaryScope,
  SideHustleMode,
  StealthMode,
} from './generated/types';

export const CANONICAL_POWERS = [
  'brawn',
  'charm',
  'command',
  'creativity',
  'curiosity',
  'deviance',
  'faith',
  'greed',
  'gusto',
  'know-how',
  'logic',
  'luck',
  'lust',
  'philosophy',
  'stealth',
  'wit',
] as const satisfies readonly Power[];

const POWER_SET: ReadonlySet<string> = new Set(CANONICAL_POWERS);
const SHORT_KEY_SET: ReadonlySet<string> = new Set(COMPACT_AXIS_SHORT_KEYS);

export function isPower(raw: string): raw is Power {
  return POWER_SET.has(raw);
}

function isShortKey(raw: string): raw is CompactAxisShortKey {
  return SHORT_KEY_SET.has(raw);
}

function asBoardTopology(raw: string): BoardTopology | undefined {
  return SWEEP_AXIS_OPTION_VALUES.board.find((v) => v === raw);
}

function asHazardMoveMode(raw: string): HazardMoveMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.hazard_move.find((v) => v === raw);
}

function asFreshHexMode(raw: string): FreshHexMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.fresh_hex.find((v) => v === raw);
}

function asGoalSwapMode(raw: string): GoalSwapMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.goal_swap.find((v) => v === raw);
}

function asSanctuaryScope(raw: string): SanctuaryScope | undefined {
  return SWEEP_AXIS_OPTION_VALUES.sanctuary_mode.find((v) => v === raw);
}

function asLuckMode(raw: string): LuckMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.luck.find((v) => v === raw);
}

function asPhilosophyMode(raw: string): PhilosophyMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.philosophy_mode.find((v) => v === raw);
}

function asCommandMode(raw: string): CommandMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.command.find((v) => v === raw);
}

function asStealthMode(raw: string): StealthMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.stealth_mode.find((v) => v === raw);
}

function asCharmMode(raw: string): CharmMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.charm_mode.find((v) => v === raw);
}

function asChaptersMode(raw: string): ChaptersMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.chapters_mode.find((v) => v === raw);
}

function asSideHustleMode(raw: string): SideHustleMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.side_hustle_mode.find((v) => v === raw);
}

function defenseScope(defense: DefenseSlot): SanctuaryScope | undefined {
  switch (defense.slot) {
    case 'none':
      return undefined;
    case 'know-how':
    case 'luck':
    case 'philosophy':
      return defense.sanctuary;
    default: {
      const exhaustive: never = defense;
      return exhaustive;
    }
  }
}

function defenseLuck(defense: DefenseSlot): LuckMode | undefined {
  switch (defense.slot) {
    case 'luck':
      return undefined;
    case 'none':
    case 'know-how':
    case 'philosophy':
      return defense.luck;
    default: {
      const exhaustive: never = defense;
      return exhaustive;
    }
  }
}

function defensePhilosophy(defense: DefenseSlot): PhilosophyMode | undefined {
  switch (defense.slot) {
    case 'philosophy':
      return undefined;
    case 'none':
    case 'know-how':
    case 'luck':
      return defense.philosophy;
    default: {
      const exhaustive: never = defense;
      return exhaustive;
    }
  }
}

export type CompactAxisQueryParams = Readonly<Partial<Record<CompactAxisShortKey, string>>>;

/**
 * Projects any algebraic `RulesetSpec` into its exact, total 14-axis representation.
 */
export function extractRulesetAxisValues(spec: RulesetSpec): Readonly<Record<AxisId, string>> {
  return {
    board: spec.board,
    'hazard-move': spec.hazardMove,
    'fresh-hex': spec.freshHex,
    'goal-swap': spec.goalSwap,
    'sanctuary-slot': spec.defense.slot,
    'sanctuary-mode': defenseScope(spec.defense) ?? 'none',
    luck: defenseLuck(spec.defense) ?? 'sanctuary',
    philosophy: defensePhilosophy(spec.defense) ?? 'sanctuary',
    command: spec.command,
    stealth: spec.stealth,
    charm: spec.charm,
    chapters: spec.chapters,
    'side-hustle': spec.sideHustle,
    'greed-reinvention': spec.greedReinvention ? 'on' : 'off',
  };
}

function applyAxisToSpec(spec: RulesetSpec, axisId: AxisId, canonical: string): RulesetSpec {
  switch (axisId) {
    case 'board': {
      const board = asBoardTopology(canonical);
      return board ? { ...spec, board } : spec;
    }
    case 'hazard-move': {
      const hazardMove = asHazardMoveMode(canonical);
      return hazardMove ? { ...spec, hazardMove } : spec;
    }
    case 'fresh-hex': {
      const freshHex = asFreshHexMode(canonical);
      return freshHex ? { ...spec, freshHex } : spec;
    }
    case 'goal-swap': {
      const goalSwap = asGoalSwapMode(canonical);
      return goalSwap ? { ...spec, goalSwap } : spec;
    }
    case 'sanctuary-slot': {
      const sanctuary = defenseScope(spec.defense) ?? CANONICAL_ACTIVE_SANCTUARY_SCOPE;
      const luck = defenseLuck(spec.defense) ?? CANONICAL_NON_SANCTUARY_LUCK;
      const philosophy = defensePhilosophy(spec.defense) ?? CANONICAL_NON_SANCTUARY_PHILOSOPHY;
      if (canonical === 'none') return { ...spec, defense: { slot: 'none', luck, philosophy } };
      if (canonical === 'know-how') {
        return { ...spec, defense: { slot: 'know-how', sanctuary, luck, philosophy } };
      }
      if (canonical === 'luck') {
        return { ...spec, defense: { slot: 'luck', sanctuary, philosophy } };
      }
      if (canonical === 'philosophy') {
        return { ...spec, defense: { slot: 'philosophy', sanctuary, luck } };
      }
      return spec;
    }
    case 'sanctuary-mode': {
      if (canonical === 'none') {
        const luck = defenseLuck(spec.defense) ?? CANONICAL_NON_SANCTUARY_LUCK;
        const philosophy = defensePhilosophy(spec.defense) ?? CANONICAL_NON_SANCTUARY_PHILOSOPHY;
        return { ...spec, defense: { slot: 'none', luck, philosophy } };
      }
      const sanctuary = asSanctuaryScope(canonical);
      if (!sanctuary) return spec;
      const d = spec.defense;
      if (d.slot === 'none') {
        return {
          ...spec,
          defense: { slot: 'know-how', sanctuary, luck: d.luck, philosophy: d.philosophy },
        };
      }
      return { ...spec, defense: { ...d, sanctuary } };
    }
    case 'luck': {
      if (canonical === 'sanctuary') {
        const sanctuary = defenseScope(spec.defense) ?? CANONICAL_ACTIVE_SANCTUARY_SCOPE;
        const philosophy = defensePhilosophy(spec.defense) ?? CANONICAL_NON_SANCTUARY_PHILOSOPHY;
        return { ...spec, defense: { slot: 'luck', sanctuary, philosophy } };
      }
      const luck = asLuckMode(canonical);
      if (!luck) return spec;
      const d = spec.defense;
      if (d.slot === 'luck') {
        return {
          ...spec,
          defense: {
            slot: 'know-how',
            sanctuary: d.sanctuary,
            luck,
            philosophy: d.philosophy,
          },
        };
      }
      return { ...spec, defense: { ...d, luck } };
    }
    case 'philosophy': {
      if (canonical === 'sanctuary') {
        const sanctuary = defenseScope(spec.defense) ?? CANONICAL_ACTIVE_SANCTUARY_SCOPE;
        const luck = defenseLuck(spec.defense) ?? CANONICAL_NON_SANCTUARY_LUCK;
        return { ...spec, defense: { slot: 'philosophy', sanctuary, luck } };
      }
      const philosophy = asPhilosophyMode(canonical);
      if (!philosophy) return spec;
      const d = spec.defense;
      if (d.slot === 'philosophy') {
        return {
          ...spec,
          defense: {
            slot: 'know-how',
            sanctuary: d.sanctuary,
            luck: d.luck,
            philosophy,
          },
        };
      }
      return { ...spec, defense: { ...d, philosophy } };
    }
    case 'command': {
      const command = asCommandMode(canonical);
      return command ? { ...spec, command } : spec;
    }
    case 'stealth': {
      const stealth = asStealthMode(canonical);
      return stealth ? { ...spec, stealth } : spec;
    }
    case 'charm': {
      const charm = asCharmMode(canonical);
      return charm ? { ...spec, charm } : spec;
    }
    case 'chapters': {
      const chapters = asChaptersMode(canonical);
      return chapters ? { ...spec, chapters } : spec;
    }
    case 'side-hustle': {
      const sideHustle = asSideHustleMode(canonical);
      return sideHustle ? { ...spec, sideHustle } : spec;
    }
    case 'greed-reinvention':
      if (canonical === 'on') return { ...spec, greedReinvention: true };
      if (canonical === 'off') return { ...spec, greedReinvention: false };
      return spec;
    default: {
      const exhaustive: never = axisId;
      return exhaustive;
    }
  }
}

/**
 * Applies compact 14-axis overrides onto `base`, returning a valid algebraic `RulesetSpec`.
 * When `sanctuary-slot` is explicitly provided, it stays authoritative over conflicting
 * `sanctuary-mode`, `luck`, or `philosophy` overrides.
 */
export function applyCompactAxisOverrides(
  base: RulesetSpec,
  overrides: Readonly<Partial<Record<AxisId, string>>>,
): RulesetSpec {
  let next = base;
  const ssRaw = overrides['sanctuary-slot'];
  const ss = ssRaw !== undefined ? normalizeAxisOption('sanctuary-slot', ssRaw) : undefined;
  if (ss !== undefined) {
    next = applyAxisToSpec(next, 'sanctuary-slot', ss);
  }

  for (const axis of AXIS_CATALOG.axes) {
    if (axis.id === 'sanctuary-slot') continue;
    const rawVal = overrides[axis.id];
    if (rawVal === undefined) continue;
    const canonical = normalizeAxisOption(axis.id, rawVal);
    if (canonical === undefined) continue;
    if (
      axis.id === 'sanctuary-mode' &&
      (ss === 'none' || (ss !== undefined && canonical === 'none'))
    )
      continue;
    if (axis.id === 'luck' && (ss === 'luck' || (ss !== undefined && canonical === 'sanctuary')))
      continue;
    if (
      axis.id === 'philosophy' &&
      (ss === 'philosophy' || (ss !== undefined && canonical === 'sanctuary'))
    )
      continue;
    next = applyAxisToSpec(next, axis.id, canonical);
  }

  return next;
}

export type EncodedRulesetUrlDiff = {
  readonly axisParams: CompactAxisQueryParams;
};

/**
 * Encodes `spec` relative to `base` using exclusively the 14 compact 2-char axis query params
 * (zero residual `rx` blob — the 14 axes cover 100% of `RulesetSpec` losslessly).
 */
export function encodeRulesetUrlDiff(spec: RulesetSpec, base: RulesetSpec): EncodedRulesetUrlDiff {
  const targetAxes = extractRulesetAxisValues(spec);
  const baseAxes = extractRulesetAxisValues(base);
  const targetSlot = targetAxes['sanctuary-slot'];

  const axisParams: Partial<Record<CompactAxisShortKey, string>> = {};
  for (const axis of AXIS_CATALOG.axes) {
    const val = targetAxes[axis.id];
    if (axis.id === 'sanctuary-mode' && targetSlot === 'none') continue;
    if (axis.id === 'luck' && targetSlot === 'luck') continue;
    if (axis.id === 'philosophy' && targetSlot === 'philosophy') continue;
    if (val === baseAxes[axis.id]) continue;
    if (isShortKey(axis.shortKey)) {
      axisParams[axis.shortKey] = val;
    }
  }

  return { axisParams };
}

export type DecodedRulesetUrlDiff = {
  readonly spec: RulesetSpec;
  readonly axisOverrides: Readonly<Partial<Record<AxisId, string>>>;
  readonly invalidTokens: readonly string[];
};

/**
 * Decodes compact 2-char axis query params onto `base` without throwing, reporting any invalid
 * tokens in `invalidTokens`.
 */
export function decodeRulesetUrlDiff(
  input: {
    readonly axisParams?: Readonly<Partial<Record<string, string | undefined>>>;
  },
  base: RulesetSpec,
): DecodedRulesetUrlDiff {
  const axisOverrides: Partial<Record<AxisId, string>> = {};
  const invalidTokens: string[] = [];

  if (input.axisParams) {
    for (const shortKey of COMPACT_AXIS_SHORT_KEYS) {
      const raw = input.axisParams[shortKey];
      if (raw === undefined) continue;
      const trimmed = raw.trim();
      if (!trimmed) {
        invalidTokens.push(`${shortKey}=`);
        continue;
      }
      const axis = AXIS_BY_SHORT_KEY[shortKey];
      if (!axis) continue;
      const canonical = normalizeAxisOption(axis.id, trimmed);
      if (canonical === undefined) {
        invalidTokens.push(`${shortKey}=${trimmed}`);
      } else {
        axisOverrides[axis.id] = canonical;
      }
    }
  }

  return {
    spec: applyCompactAxisOverrides(base, axisOverrides),
    axisOverrides,
    invalidTokens,
  };
}
