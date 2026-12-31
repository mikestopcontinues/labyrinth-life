import { normalizeAxisOption } from './axes';
import {
  AXIS_OPTION_VALUES,
  SWEEP_AXIS_OPTION_VALUES,
  type SweepAxisKey,
} from './generated/axisCatalog';
import type { DefenseSlot, LuckMode, PhilosophyMode, SanctuaryScope } from './generated/types';

type AxisOptionValue<K extends SweepAxisKey> = (typeof AXIS_OPTION_VALUES)[K][number];
type SweepAxisOptionValue<K extends SweepAxisKey> = (typeof SWEEP_AXIS_OPTION_VALUES)[K][number];

/** Canonical active Sanctuary scope matching Rust `SanctuaryScope::default()`. */
export const CANONICAL_ACTIVE_SANCTUARY_SCOPE: SanctuaryScope = 'self-or-perim';

/** Canonical non-Sanctuary Luck variant matching Rust `LuckMode::default()`. */
export const CANONICAL_NON_SANCTUARY_LUCK: LuckMode = 'draw3-keep3';

/** Canonical non-Sanctuary Philosophy variant matching Rust `PhilosophyMode::default()`. */
export const CANONICAL_NON_SANCTUARY_PHILOSOPHY: PhilosophyMode = 'discard-blind-top';

function resolveAllowedSweepOption<K extends SweepAxisKey>(
  key: K,
  raw: string | undefined,
  fallback: SweepAxisOptionValue<K>,
): SweepAxisOptionValue<K> {
  const normalized = raw ? normalizeAxisOption(key, raw) : undefined;
  if (!normalized) return fallback;
  const allowed: readonly SweepAxisOptionValue<K>[] = SWEEP_AXIS_OPTION_VALUES[key];
  return allowed.find((val) => val === normalized) ?? fallback;
}

function resolveAllowedAxisOption<K extends SweepAxisKey>(
  key: K,
  raw: string | undefined,
  fallback: AxisOptionValue<K>,
): AxisOptionValue<K> {
  const normalized = raw ? normalizeAxisOption(key, raw) : undefined;
  if (!normalized) return fallback;
  const allowed: readonly AxisOptionValue<K>[] = AXIS_OPTION_VALUES[key];
  return allowed.find((val) => val === normalized) ?? fallback;
}

function asSanctuaryScope(raw: string): SanctuaryScope | undefined {
  return SWEEP_AXIS_OPTION_VALUES.sanctuary_mode.find((val) => val === raw);
}

function asLuckMode(raw: string): LuckMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.luck.find((val) => val === raw);
}

function asPhilosophyMode(raw: string): PhilosophyMode | undefined {
  return SWEEP_AXIS_OPTION_VALUES.philosophy_mode.find((val) => val === raw);
}

export function resolveEffectiveSanctuarySlot(
  sanctuarySlot?: string,
): SweepAxisOptionValue<'sanctuary_slot'> {
  return resolveAllowedSweepOption('sanctuary_slot', sanctuarySlot, 'know-how');
}

/**
 * Resolves effective Sanctuary scope matching Rust `DefenseSlot`:
 * - `sanctuary_slot = 'none'` -> `'none'`
 * - active slot with missing or `'none'` scope -> `'self-or-perim'`
 */
export function resolveEffectiveSanctuaryMode(
  sanctuarySlot: string,
  sanctuaryMode?: string,
): AxisOptionValue<'sanctuary_mode'> {
  const slot = resolveEffectiveSanctuarySlot(sanctuarySlot);
  if (slot === 'none') return 'none';
  const resolved = resolveAllowedAxisOption(
    'sanctuary_mode',
    sanctuaryMode,
    CANONICAL_ACTIVE_SANCTUARY_SCOPE,
  );
  return resolved === 'none' ? CANONICAL_ACTIVE_SANCTUARY_SCOPE : resolved;
}

/**
 * Resolves effective Luck mode enforcing the single-Sanctuary invariant:
 * - `sanctuary_slot = 'luck'` -> `'sanctuary'`
 * - otherwise, if `luck === 'sanctuary'` or missing -> `'draw3-keep3'`
 */
export function resolveEffectiveLuck(
  sanctuarySlot: string,
  luck?: string,
): AxisOptionValue<'luck'> {
  const slot = resolveEffectiveSanctuarySlot(sanctuarySlot);
  if (slot === 'luck') return 'sanctuary';
  const resolved = resolveAllowedSweepOption('luck', luck, CANONICAL_NON_SANCTUARY_LUCK);
  return resolved;
}

/**
 * Resolves effective Philosophy mode enforcing the single-Sanctuary invariant:
 * - `sanctuary_slot = 'philosophy'` -> `'sanctuary'`
 * - otherwise, if `philosophy === 'sanctuary'` or missing -> `'discard-blind-top'`
 */
export function resolveEffectivePhilosophy(
  sanctuarySlot: string,
  philosophy?: string,
): AxisOptionValue<'philosophy_mode'> {
  const slot = resolveEffectiveSanctuarySlot(sanctuarySlot);
  if (slot === 'philosophy') return 'sanctuary';
  const resolved = resolveAllowedSweepOption(
    'philosophy_mode',
    philosophy,
    CANONICAL_NON_SANCTUARY_PHILOSOPHY,
  );
  return resolved;
}

export interface CoupledDefenseInput {
  readonly sanctuary_slot: string;
  readonly sanctuary_mode?: string | undefined;
  readonly luck?: string | undefined;
  readonly philosophy_mode?: string | undefined;
}

export interface ResolvedDefenseAxes {
  readonly sanctuary_slot: SweepAxisOptionValue<'sanctuary_slot'>;
  readonly sanctuary_mode: AxisOptionValue<'sanctuary_mode'>;
  readonly luck: AxisOptionValue<'luck'>;
  readonly philosophy_mode: AxisOptionValue<'philosophy_mode'>;
}

/**
 * Resolves all 4 coupled `DefenseSlot` axes in one canonical pass.
 */
export function resolveCoupledDefenseAxes(input: CoupledDefenseInput): ResolvedDefenseAxes {
  const sanctuary_slot = resolveEffectiveSanctuarySlot(input.sanctuary_slot);
  return {
    sanctuary_slot,
    sanctuary_mode: resolveEffectiveSanctuaryMode(sanctuary_slot, input.sanctuary_mode),
    luck: resolveEffectiveLuck(sanctuary_slot, input.luck),
    philosophy_mode: resolveEffectivePhilosophy(sanctuary_slot, input.philosophy_mode),
  };
}

type DefenseCoherenceField = 'sanctuarySlot' | 'sanctuaryMode' | 'luck' | 'philosophy';

export type DefenseCoherenceViolation = {
  readonly code:
    | 'INVALID_AXIS_VALUE'
    | 'MISSING_SANCTUARY_SCOPE'
    | 'UNEXPECTED_SANCTUARY_SCOPE'
    | 'LUCK_SANCTUARY_CONFLICT'
    | 'PHILOSOPHY_SANCTUARY_CONFLICT';
  readonly fields: readonly DefenseCoherenceField[];
  readonly message: string;
};

export type DefenseCoherenceResult =
  | { readonly ok: true; readonly defense: DefenseSlot }
  | { readonly ok: false; readonly violations: readonly DefenseCoherenceViolation[] };

/**
 * Strictly validates a flat 4-axis defense assignment and lifts it into an algebraic `DefenseSlot`,
 * mirroring Rust `RulesetSpec::try_from_axis_assignment`.
 */
export function validateDefenseCoherence(input: CoupledDefenseInput): DefenseCoherenceResult {
  const violations: DefenseCoherenceViolation[] = [];

  const slotNorm = normalizeAxisOption('sanctuary-slot', input.sanctuary_slot);
  const slot = SWEEP_AXIS_OPTION_VALUES.sanctuary_slot.find((val) => val === slotNorm);
  if (!slot) {
    return {
      ok: false,
      violations: [
        {
          code: 'INVALID_AXIS_VALUE',
          fields: ['sanctuarySlot'],
          message: `Unknown sanctuary_slot value '${input.sanctuary_slot}'.`,
        },
      ],
    };
  }

  const rawSm =
    input.sanctuary_mode !== undefined
      ? input.sanctuary_mode
      : slot === 'none'
        ? 'none'
        : CANONICAL_ACTIVE_SANCTUARY_SCOPE;
  const sm = normalizeAxisOption('sanctuary-mode', rawSm);
  if (!sm) {
    violations.push({
      code: 'INVALID_AXIS_VALUE',
      fields: ['sanctuaryMode'],
      message: `Unknown sanctuary_mode value '${rawSm}'.`,
    });
  }

  const rawLk =
    input.luck !== undefined
      ? input.luck
      : slot === 'luck'
        ? 'sanctuary'
        : CANONICAL_NON_SANCTUARY_LUCK;
  const lk = normalizeAxisOption('luck', rawLk);
  if (!lk) {
    violations.push({
      code: 'INVALID_AXIS_VALUE',
      fields: ['luck'],
      message: `Unknown luck value '${rawLk}'.`,
    });
  }

  const rawPh =
    input.philosophy_mode !== undefined
      ? input.philosophy_mode
      : slot === 'philosophy'
        ? 'sanctuary'
        : CANONICAL_NON_SANCTUARY_PHILOSOPHY;
  const ph = normalizeAxisOption('philosophy', rawPh);
  if (!ph) {
    violations.push({
      code: 'INVALID_AXIS_VALUE',
      fields: ['philosophy'],
      message: `Unknown philosophy_mode value '${rawPh}'.`,
    });
  }

  if (violations.length > 0 || !sm || !lk || !ph) {
    return { ok: false, violations };
  }

  switch (slot) {
    case 'none': {
      if (sm !== 'none') {
        violations.push({
          code: 'UNEXPECTED_SANCTUARY_SCOPE',
          fields: ['sanctuarySlot', 'sanctuaryMode'],
          message: `sanctuary_slot=none requires sanctuary_mode=none, got '${sm}'.`,
        });
      }
      const luck = asLuckMode(lk);
      if (!luck) {
        violations.push({
          code: 'LUCK_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'luck'],
          message: `luck=${lk} conflicts with sanctuary_slot=none.`,
        });
      }
      const philosophy = asPhilosophyMode(ph);
      if (!philosophy) {
        violations.push({
          code: 'PHILOSOPHY_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'philosophy'],
          message: `philosophy_mode=${ph} conflicts with sanctuary_slot=none.`,
        });
      }
      if (violations.length > 0 || !luck || !philosophy) return { ok: false, violations };
      return { ok: true, defense: { slot: 'none', luck, philosophy } };
    }
    case 'know-how': {
      const sanctuary = asSanctuaryScope(sm);
      if (!sanctuary) {
        violations.push({
          code: 'MISSING_SANCTUARY_SCOPE',
          fields: ['sanctuarySlot', 'sanctuaryMode'],
          message: 'sanctuary_slot=know-how requires a non-none sanctuary_mode.',
        });
      }
      const luck = asLuckMode(lk);
      if (!luck) {
        violations.push({
          code: 'LUCK_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'luck'],
          message: `luck=${lk} conflicts with sanctuary_slot=know-how.`,
        });
      }
      const philosophy = asPhilosophyMode(ph);
      if (!philosophy) {
        violations.push({
          code: 'PHILOSOPHY_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'philosophy'],
          message: `philosophy_mode=${ph} conflicts with sanctuary_slot=know-how.`,
        });
      }
      if (violations.length > 0 || !sanctuary || !luck || !philosophy) {
        return { ok: false, violations };
      }
      return { ok: true, defense: { slot: 'know-how', sanctuary, luck, philosophy } };
    }
    case 'luck': {
      const sanctuary = asSanctuaryScope(sm);
      if (!sanctuary) {
        violations.push({
          code: 'MISSING_SANCTUARY_SCOPE',
          fields: ['sanctuarySlot', 'sanctuaryMode'],
          message: 'sanctuary_slot=luck requires a non-none sanctuary_mode.',
        });
      }
      if (lk !== 'sanctuary') {
        violations.push({
          code: 'LUCK_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'luck'],
          message: `sanctuary_slot=luck requires luck=sanctuary, got '${lk}'.`,
        });
      }
      const philosophy = asPhilosophyMode(ph);
      if (!philosophy) {
        violations.push({
          code: 'PHILOSOPHY_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'philosophy'],
          message: `philosophy_mode=${ph} conflicts with sanctuary_slot=luck.`,
        });
      }
      if (violations.length > 0 || !sanctuary || !philosophy) {
        return { ok: false, violations };
      }
      return { ok: true, defense: { slot: 'luck', sanctuary, philosophy } };
    }
    case 'philosophy': {
      const sanctuary = asSanctuaryScope(sm);
      if (!sanctuary) {
        violations.push({
          code: 'MISSING_SANCTUARY_SCOPE',
          fields: ['sanctuarySlot', 'sanctuaryMode'],
          message: 'sanctuary_slot=philosophy requires a non-none sanctuary_mode.',
        });
      }
      if (ph !== 'sanctuary') {
        violations.push({
          code: 'PHILOSOPHY_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'philosophy'],
          message: `sanctuary_slot=philosophy requires philosophy_mode=sanctuary, got '${ph}'.`,
        });
      }
      const luck = asLuckMode(lk);
      if (!luck) {
        violations.push({
          code: 'LUCK_SANCTUARY_CONFLICT',
          fields: ['sanctuarySlot', 'luck'],
          message: `luck=${lk} conflicts with sanctuary_slot=philosophy.`,
        });
      }
      if (violations.length > 0 || !sanctuary || !luck) {
        return { ok: false, violations };
      }
      return { ok: true, defense: { slot: 'philosophy', sanctuary, luck } };
    }
    default: {
      const exhaustive: never = slot;
      return exhaustive;
    }
  }
}

export interface DefenseSweepGridInput {
  readonly sanctuary_slot: readonly string[];
  readonly sanctuary_mode: readonly string[];
  readonly luck: readonly string[];
  readonly philosophy_mode: readonly string[];
}

export interface DefenseSweepGridCounts {
  readonly defenseComboCount: number;
  readonly activeSanctuaryScopeCount: number;
  readonly nonSanctuaryLuckCount: number;
  readonly nonSanctuaryPhilosophyCount: number;
  readonly usesSanctuaryMode: boolean;
  readonly usesLuck: boolean;
  readonly usesPhilosophy: boolean;
}

/**
 * Computes exact algebraic `DefenseSlot` sweep cardinality (`12 + 60 + 20 + 15 = 107` on the full
 * v13 defense space), excluding sentinel values (`"none"` / `"sanctuary"`).
 */
export function computeDefenseSweepGridCounts(
  input: DefenseSweepGridInput,
): DefenseSweepGridCounts {
  const slots = new Set(input.sanctuary_slot);
  const activeSanctuaryScopeCount = input.sanctuary_mode.filter((m) => m !== 'none').length;
  const nonSanctuaryLuckCount = input.luck.filter((l) => l !== 'sanctuary').length;
  const nonSanctuaryPhilosophyCount = input.philosophy_mode.filter((p) => p !== 'sanctuary').length;

  const sm = Math.max(1, activeSanctuaryScopeCount);
  const lk = Math.max(1, nonSanctuaryLuckCount);
  const ph = Math.max(1, nonSanctuaryPhilosophyCount);

  let defenseComboCount = 0;
  if (slots.has('none')) defenseComboCount += lk * ph;
  if (slots.has('know-how')) defenseComboCount += sm * lk * ph;
  if (slots.has('luck')) defenseComboCount += sm * ph;
  if (slots.has('philosophy')) defenseComboCount += sm * lk;

  return {
    defenseComboCount,
    activeSanctuaryScopeCount,
    nonSanctuaryLuckCount,
    nonSanctuaryPhilosophyCount,
    usesSanctuaryMode: slots.has('know-how') || slots.has('luck') || slots.has('philosophy'),
    usesLuck: slots.has('none') || slots.has('know-how') || slots.has('philosophy'),
    usesPhilosophy: slots.has('none') || slots.has('know-how') || slots.has('luck'),
  };
}
