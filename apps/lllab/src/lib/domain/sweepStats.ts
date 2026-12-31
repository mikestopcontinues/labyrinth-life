import { computeDefenseSweepGridCounts } from '@lablife/contract';
import {
  LAZY_SURROGATE_THRESHOLD,
  resolveSweepChaptersMode,
  resolveSweepCharmMode,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepGreedReinvention,
  resolveSweepPhilosophyMode,
  resolveSweepSideHustleMode,
  resolveSweepStealthMode,
  resolveTargetRange,
  TARGET_RANGE_MAX_BOUND,
  TARGET_RANGE_MIN_BOUND,
  WARN_ORANGE_CONFIGS,
  WARN_YELLOW_CONFIGS,
  type SweepConfig,
} from './sweepSchemas';

type GuardrailLevel = 'ok' | 'caution' | 'heavy' | 'massive';

export interface SweepStats {
  readonly totalConfigs: number;
  readonly totalCells: number;
  readonly defenseComboCount: number;
  readonly usesSanctuaryMode: boolean;
  readonly usesLuck: boolean;
  readonly usesPhilosophy: boolean;
  readonly guardrail: GuardrailLevel;
  readonly validationErrors: readonly string[];
}

/**
 * Exact combinatorial mirror of `lablife_lab::surrogate::CartesianSpace` v13 grid expansion.
 */
export function computeSweepStats(config: SweepConfig): SweepStats {
  const { axes } = config;
  const errors: string[] = [];

  const freshHex = resolveSweepFreshHex(axes);
  const goalSwap = resolveSweepGoalSwap(axes);
  const philosophyMode = resolveSweepPhilosophyMode(axes);
  const stealthMode = resolveSweepStealthMode(axes);
  const charmMode = resolveSweepCharmMode(axes);
  const chaptersMode = resolveSweepChaptersMode(axes);
  const sideHustleMode = resolveSweepSideHustleMode(axes);
  const greedReinvention = resolveSweepGreedReinvention(axes);

  const defense = computeDefenseSweepGridCounts({
    sanctuary_slot: axes.sanctuary_slot,
    sanctuary_mode: axes.sanctuary_mode,
    luck: axes.luck,
    philosophy_mode: philosophyMode,
  });

  if (axes.board.length === 0) errors.push('Select at least 1 board.');
  if (axes.hazard_move.length === 0) errors.push('Select at least 1 hazard movement rule.');
  if (freshHex.length === 0) errors.push('Select at least 1 Fresh-hex scoring mode.');
  if (goalSwap.length === 0) errors.push('Select at least 1 Void goal swap mode.');
  if (axes.sanctuary_slot.length === 0) errors.push('Select at least 1 Sanctuary slot.');
  if (defense.usesSanctuaryMode && defense.activeSanctuaryScopeCount === 0) {
    errors.push('Select at least 1 Sanctuary scope when Sanctuary replaces a power.');
  }
  if (defense.usesLuck && defense.nonSanctuaryLuckCount === 0) {
    errors.push('Select at least 1 non-Sanctuary Luck variant.');
  }
  if (defense.usesPhilosophy && defense.nonSanctuaryPhilosophyCount === 0) {
    errors.push('Select at least 1 non-Sanctuary Philosophy variant.');
  }
  if (axes.command.length === 0) errors.push('Select at least 1 Command rule.');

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

  const totalConfigs =
    axes.board.length *
    axes.hazard_move.length *
    freshHex.length *
    goalSwap.length *
    defense.defenseComboCount *
    axes.command.length *
    stealthMode.length *
    charmMode.length *
    chaptersMode.length *
    sideHustleMode.length *
    greedReinvention.length;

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
    defenseComboCount: defense.defenseComboCount,
    usesSanctuaryMode: defense.usesSanctuaryMode,
    usesLuck: defense.usesLuck,
    usesPhilosophy: defense.usesPhilosophy,
    guardrail,
    validationErrors: errors,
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

function normalizeSweepConfigForEquality(c: SweepConfig): string {
  return JSON.stringify({
    axes: {
      board: [...c.axes.board].toSorted(),
      hazard_move: [...c.axes.hazard_move].toSorted(),
      fresh_hex: [...resolveSweepFreshHex(c.axes)].toSorted(),
      goal_swap: [...resolveSweepGoalSwap(c.axes)].toSorted(),
      sanctuary_slot: [...c.axes.sanctuary_slot].toSorted(),
      sanctuary_mode: [...c.axes.sanctuary_mode].toSorted(),
      luck: [...c.axes.luck].toSorted(),
      philosophy_mode: [...resolveSweepPhilosophyMode(c.axes)].toSorted(),
      command: [...c.axes.command].toSorted(),
      stealth_mode: [...resolveSweepStealthMode(c.axes)].toSorted(),
      charm_mode: [...resolveSweepCharmMode(c.axes)].toSorted(),
      chapters_mode: [...resolveSweepChaptersMode(c.axes)].toSorted(),
      side_hustle_mode: [...resolveSweepSideHustleMode(c.axes)].toSorted(),
      greed_reinvention: [...resolveSweepGreedReinvention(c.axes)].toSorted(),
    },
    targetRange: resolveTargetRange(c),
    constraints: c.constraints,
    sampler: c.sampler,
  });
}

export function sweepConfigDraftEqual(a: SweepConfig, b: SweepConfig): boolean {
  return normalizeSweepConfigForEquality(a) === normalizeSweepConfigForEquality(b);
}
