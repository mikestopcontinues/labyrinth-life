import { normalizeAxisOption } from './axes';
import {
  AXIS_OPTION_VALUES,
  SWEEP_AXIS_OPTION_VALUES,
  type SweepAxisKey,
} from './generated/axisCatalog';

type AxisOptionValue<K extends SweepAxisKey> = (typeof AXIS_OPTION_VALUES)[K][number];
type SweepAxisOptionValue<K extends SweepAxisKey> = (typeof SWEEP_AXIS_OPTION_VALUES)[K][number];

/**
 * Canonical non-Sanctuary Luck fallback matching Rust `crates/lablife-core/src/axes/apply.rs`
 * (`LuckMode::Draw3Keep3` whenever `sanctuary_slot` moves away from `'luck'`).
 */
export const CANONICAL_NON_SANCTUARY_LUCK: SweepAxisOptionValue<'luck'> = 'draw3-keep3';

/**
 * Canonical active Sanctuary scope fallback matching Rust `CartesianSpace::from_sweep_config`
 * (`"perim-only"` when an active Sanctuary slot lacks a non-none mode).
 */
const CANONICAL_ACTIVE_SANCTUARY_MODE: AxisOptionValue<'sanctuary_mode'> = 'perim-only';

export type EffectiveKnowHowOverride = '' | 'remove-only' | 'remove-and-draw';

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

/**
 * Returns true for hazard profiles with `void_points == 0` (`canonical`, `mismatch-only`,
 * and registered aliases like `canon`), matching Rust `is_zero_void_hazard`.
 */
export function isZeroVoidHazard(hazards: string): boolean {
  const normalized = normalizeAxisOption('hazards', hazards);
  return normalized === 'canonical' || normalized === 'mismatch-only';
}

export function resolveEffectiveMarketMode(
  marketMode?: string,
): SweepAxisOptionValue<'market_mode'> {
  return resolveAllowedSweepOption('market_mode', marketMode, 'blind-deck');
}

/**
 * Returns true when `marketMode` denotes an active Open Market (`open-2`/`open-3` or wire
 * spellings `open2`/`open3`).
 */
export function isOpenMarket(marketMode?: string): boolean {
  return resolveEffectiveMarketMode(marketMode) !== 'blind-deck';
}

function isMarketGoalSwapConflict(marketMode?: string, goalSwap?: string): boolean {
  return (
    isOpenMarket(marketMode) && normalizeAxisOption('goal_swap', goalSwap ?? '') === 'crossroads3'
  );
}

function resolveEffectiveSanctuarySlot(
  sanctuarySlot?: string,
): SweepAxisOptionValue<'sanctuary_slot'> {
  return resolveAllowedSweepOption('sanctuary_slot', sanctuarySlot, 'none');
}

/**
 * Resolves effective Know-How behavior matching Rust `resolve_effective_know_how` /
 * `effective_know_how`:
 * - `sanctuary_slot = 'know-how'` -> `''` (Know-How is replaced by Sanctuary)
 * - `sanctuary_slot = 'deviance'` -> defaults to `'remove-and-draw'` unless `'remove-only'`
 * - `sanctuary_slot = 'none' | 'luck'` -> defaults to `'remove-only'` unless `'remove-and-draw'`
 */
export function resolveEffectiveKnowHow(
  sanctuarySlot: string,
  knowHowOverride?: string,
): EffectiveKnowHowOverride {
  const slot = resolveEffectiveSanctuarySlot(sanctuarySlot);
  if (slot === 'know-how') return '';
  const normalized = knowHowOverride
    ? normalizeAxisOption('know_how_override', knowHowOverride)
    : undefined;
  if (slot === 'deviance') {
    return normalized === 'remove-only' ? 'remove-only' : 'remove-and-draw';
  }
  return normalized === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only';
}

/**
 * Resolves effective Luck mode enforcing the single-Sanctuary invariant:
 * - `sanctuary_slot = 'luck'` -> `'sanctuary'`
 * - otherwise, if `luck === 'sanctuary'` or missing -> `'draw3-keep3'` (Rust `apply.rs` fallback)
 */
export function resolveEffectiveLuck(
  sanctuarySlot: string,
  luck?: string,
): SweepAxisOptionValue<'luck'> {
  const slot = resolveEffectiveSanctuarySlot(sanctuarySlot);
  if (slot === 'luck') return 'sanctuary';
  const resolved = resolveAllowedSweepOption('luck', luck, CANONICAL_NON_SANCTUARY_LUCK);
  return resolved === 'sanctuary' ? CANONICAL_NON_SANCTUARY_LUCK : resolved;
}

/**
 * Resolves effective Sanctuary scope:
 * - `sanctuary_slot = 'none'` -> `'none'`
 * - active slot with missing or `'none'` scope -> `'perim-only'`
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
    CANONICAL_ACTIVE_SANCTUARY_MODE,
  );
  return resolved === 'none' ? CANONICAL_ACTIVE_SANCTUARY_MODE : resolved;
}

/**
 * Resolves effective Void Goal Swap mode:
 * - non-`optional-swap` void rule -> `'blind-top'`
 * - Open Market (`open-2`/`open-3`) + `'crossroads3'` -> `'draw2-pick1'`
 */
export function resolveEffectiveGoalSwap(
  voidRule: string,
  goalSwap?: string,
  marketMode?: string,
): SweepAxisOptionValue<'goal_swap'> {
  if (normalizeAxisOption('void_rule', voidRule) !== 'optional-swap') {
    return 'blind-top';
  }
  const raw = resolveAllowedSweepOption('goal_swap', goalSwap, 'blind-top');
  if (marketMode !== undefined && isMarketGoalSwapConflict(marketMode, raw)) {
    return 'draw2-pick1';
  }
  return raw;
}

/**
 * Resolves effective Creativity scope: `'board-or-market'` is only active under an Open Market.
 */
export function resolveEffectiveCreativityMode(
  marketMode?: string,
  creativityMode?: string,
): SweepAxisOptionValue<'creativity_mode'> {
  return isOpenMarket(marketMode) &&
    normalizeAxisOption('creativity_mode', creativityMode ?? '') === 'board-or-market'
    ? 'board-or-market'
    : 'board-only';
}

export interface CoupledAxesInput {
  readonly void_rule: string;
  readonly luck: string;
  readonly sanctuary_slot: string;
  readonly sanctuary_mode: string;
  readonly know_how_override?: string | undefined;
  readonly goal_swap?: string | undefined;
  readonly market_mode?: string | undefined;
  readonly creativity_mode?: string | undefined;
}

export interface ResolvedCoupledAxes {
  readonly sanctuary_slot: SweepAxisOptionValue<'sanctuary_slot'>;
  readonly sanctuary_mode: AxisOptionValue<'sanctuary_mode'>;
  readonly luck: SweepAxisOptionValue<'luck'>;
  readonly know_how_override: EffectiveKnowHowOverride;
  readonly market_mode: SweepAxisOptionValue<'market_mode'>;
  readonly goal_swap: SweepAxisOptionValue<'goal_swap'>;
  readonly creativity_mode: SweepAxisOptionValue<'creativity_mode'>;
}

/**
 * Resolves all cross-coupled ruleset axes in one canonical pass (Sanctuary single-slot × Luck ×
 * Sanctuary scope × Know-How override, Void rule × Goal swap × Open Market, Creativity × Open
 * Market), guaranteeing bit-exact agreement across Playtest deep links and priority queues.
 */
export function resolveCoupledRulesetAxes(axes: CoupledAxesInput): ResolvedCoupledAxes {
  const sanctuary_slot = resolveEffectiveSanctuarySlot(axes.sanctuary_slot);
  const market_mode = resolveEffectiveMarketMode(axes.market_mode);
  return {
    sanctuary_slot,
    sanctuary_mode: resolveEffectiveSanctuaryMode(sanctuary_slot, axes.sanctuary_mode),
    luck: resolveEffectiveLuck(sanctuary_slot, axes.luck),
    know_how_override: resolveEffectiveKnowHow(sanctuary_slot, axes.know_how_override),
    market_mode,
    goal_swap: resolveEffectiveGoalSwap(axes.void_rule, axes.goal_swap, market_mode),
    creativity_mode: resolveEffectiveCreativityMode(market_mode, axes.creativity_mode),
  };
}

type RulesetCoherenceField =
  | 'devianceMode'
  | 'knowHowMode'
  | 'luckMode'
  | 'marketMode'
  | 'goalSwapMode'
  | 'creativityMode';

export type RulesetCoherenceViolation = {
  readonly code:
    | 'MULTIPLE_SANCTUARY_SLOTS'
    | 'MARKET_AND_CROSSROADS_CONFLICT'
    | 'CREATIVITY_REQUIRES_OPEN_MARKET';
  readonly fields: readonly RulesetCoherenceField[];
  readonly message: string;
};

export type RulesetCoherenceResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly violations: readonly RulesetCoherenceViolation[] };

interface RulesetCoherenceInput {
  readonly devianceMode?: string | undefined;
  readonly knowHowMode?: string | undefined;
  readonly luckMode?: string | undefined;
  readonly marketMode?: string | undefined;
  readonly goalSwapMode?: string | undefined;
  readonly creativityMode?: string | undefined;
}

/**
 * Enforces the cross-field algebraic invariants from Rust `RulesetSpec::try_from_config`:
 * 1. At most one power slot (`devianceMode`, `knowHowMode`, `luckMode`) may be `'sanctuary'`.
 * 2. Open Market (`marketMode !== 'blind-deck'`) cannot be combined with `goalSwapMode: 'crossroads3'`.
 * 3. `creativityMode: 'board-or-market'` requires an Open Market (`marketMode !== 'blind-deck'`).
 */
export function validateRulesetCoherence(ruleset: RulesetCoherenceInput): RulesetCoherenceResult {
  const violations: RulesetCoherenceViolation[] = [];

  const sanctuaryFields: RulesetCoherenceField[] = [];
  const sanctuaryNames: string[] = [];
  if (ruleset.devianceMode === 'sanctuary') {
    sanctuaryFields.push('devianceMode');
    sanctuaryNames.push('deviance');
  }
  if (ruleset.knowHowMode === 'sanctuary') {
    sanctuaryFields.push('knowHowMode');
    sanctuaryNames.push('know-how');
  }
  if (ruleset.luckMode === 'sanctuary') {
    sanctuaryFields.push('luckMode');
    sanctuaryNames.push('luck');
  }
  if (sanctuaryFields.length > 1) {
    violations.push({
      code: 'MULTIPLE_SANCTUARY_SLOTS',
      fields: sanctuaryFields,
      message: `At most one power may hold Sanctuary (conflicting slots: ${sanctuaryNames.join(' + ')}).`,
    });
  }

  const openMarket = isOpenMarket(ruleset.marketMode);
  const goalSwapMode = ruleset.goalSwapMode ?? 'blind-top';
  if (openMarket && goalSwapMode === 'crossroads3') {
    violations.push({
      code: 'MARKET_AND_CROSSROADS_CONFLICT',
      fields: ['marketMode', 'goalSwapMode'],
      message: 'Open Market (open2/open3) cannot be combined with Crossroads 3 goal swaps.',
    });
  }

  const creativityMode = ruleset.creativityMode ?? 'board-only';
  if (!openMarket && creativityMode === 'board-or-market') {
    violations.push({
      code: 'CREATIVITY_REQUIRES_OPEN_MARKET',
      fields: ['creativityMode', 'marketMode'],
      message: 'Creativity "board-or-market" requires an Open Market (open2 or open3).',
    });
  }

  return violations.length === 0 ? { ok: true } : { ok: false, violations };
}

export interface CoupledSweepGridInput {
  readonly hazards: readonly string[];
  readonly void_rule: readonly string[];
  readonly goal_swap: readonly string[];
  readonly market_mode: readonly string[];
  readonly creativity_mode: readonly string[];
  readonly luck: readonly string[];
  readonly sanctuary_slot: readonly string[];
  readonly sanctuary_mode: readonly string[];
  readonly know_how_override: readonly string[];
  readonly requireCoherent: boolean;
}

export interface CoupledSweepGridCounts {
  readonly luckSanctuaryCombos: number;
  readonly sanctuaryComboCount: number;
  readonly hazardVoidPairs: number;
  readonly excludedIncoherentPairs: number;
  readonly nonSanctuaryLuckCount: number;
  readonly usesSanctuaryMode: boolean;
  readonly usesKnowHow: boolean;
  readonly usesGoalSwap: boolean;
  readonly usesLuck: boolean;
  readonly usesCreativityMode: boolean;
}

/**
 * Computes the coupled Luck × Sanctuary and Hazard × Void × GoalSwap × Market × Creativity
 * combinatorial factor counts, matching Rust `CartesianSpace::from_sweep_config`.
 */
export function computeCoupledSweepGridCounts(
  input: CoupledSweepGridInput,
): CoupledSweepGridCounts {
  const usesSanctuaryMode =
    input.sanctuary_slot.includes('know-how') ||
    input.sanctuary_slot.includes('luck') ||
    input.sanctuary_slot.includes('deviance');
  const usesKnowHow =
    input.sanctuary_slot.includes('none') ||
    input.sanctuary_slot.includes('luck') ||
    input.sanctuary_slot.includes('deviance');
  const usesGoalSwap = input.void_rule.includes('optional-swap');
  const nonSanctuaryLuckCount = input.luck.filter((l) => l !== 'sanctuary').length;
  const usesLuck = input.sanctuary_slot.some((s) => s !== 'luck');
  const usesCreativityMode = input.market_mode.some((m) => isOpenMarket(m));

  let luckSanctuaryCombos = 0;
  let sanctuaryComboCount = 0;
  if (input.sanctuary_slot.includes('none')) {
    const kh = Math.max(1, input.know_how_override.length);
    sanctuaryComboCount += kh;
    luckSanctuaryCombos += nonSanctuaryLuckCount * kh;
  }
  if (input.sanctuary_slot.includes('know-how')) {
    const sm = Math.max(1, input.sanctuary_mode.length);
    sanctuaryComboCount += sm;
    luckSanctuaryCombos += nonSanctuaryLuckCount * sm;
  }
  if (input.sanctuary_slot.includes('luck')) {
    const smkh =
      Math.max(1, input.sanctuary_mode.length) * Math.max(1, input.know_how_override.length);
    sanctuaryComboCount += smkh;
    luckSanctuaryCombos += smkh;
  }
  if (input.sanctuary_slot.includes('deviance')) {
    const smkh =
      Math.max(1, input.sanctuary_mode.length) * Math.max(1, input.know_how_override.length);
    sanctuaryComboCount += smkh;
    luckSanctuaryCombos += nonSanctuaryLuckCount * smkh;
  }

  let hazardVoidPairs = 0;
  let excludedIncoherentPairs = 0;
  const effectiveGoalSwaps = input.goal_swap.length > 0 ? input.goal_swap : ['blind-top'];
  for (const h of input.hazards) {
    for (const vr of input.void_rule) {
      const gsList = vr === 'optional-swap' ? effectiveGoalSwaps : ['blind-top'];
      if (input.requireCoherent && vr === 'optional-swap' && isZeroVoidHazard(h)) {
        excludedIncoherentPairs += gsList.length;
        continue;
      }
      for (const gs of gsList) {
        for (const mkt of input.market_mode) {
          if (isMarketGoalSwapConflict(mkt, gs)) {
            excludedIncoherentPairs += 1;
            continue;
          }
          const crCount = isOpenMarket(mkt) ? Math.max(1, input.creativity_mode.length) : 1;
          hazardVoidPairs += crCount;
        }
      }
    }
  }

  return {
    luckSanctuaryCombos,
    sanctuaryComboCount,
    hazardVoidPairs,
    excludedIncoherentPairs,
    nonSanctuaryLuckCount,
    usesSanctuaryMode,
    usesKnowHow,
    usesGoalSwap,
    usesLuck,
    usesCreativityMode,
  };
}
