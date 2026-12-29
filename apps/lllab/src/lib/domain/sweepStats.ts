import { computeCoupledSweepGridCounts } from '@lablife/contract';
import {
  LAZY_SURROGATE_THRESHOLD,
  resolveSweepChaptersMode,
  resolveSweepCreativityMode,
  resolveSweepFaithMode,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepGreedReinvention,
  resolveSweepLastLapFinale,
  resolveSweepMarketMode,
  resolveSweepMidStridePlay,
  resolveSweepMoveSteps,
  resolveSweepPowerUse,
  resolveSweepSideHustleMode,
  resolveSweepTwoPlayerMode,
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
 * Exact combinatorial mirror of `lablife_lab::surrogate::CartesianSpace` grid expansion.
 */
export function computeSweepStats(config: SweepConfig): SweepStats {
  const { axes, constraints } = config;
  const errors: string[] = [];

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

  const coupled = computeCoupledSweepGridCounts({
    hazards: axes.hazards,
    void_rule: axes.void_rule,
    goal_swap: goalSwap,
    market_mode: marketMode,
    creativity_mode: creativityMode,
    luck: axes.luck,
    sanctuary_slot: axes.sanctuary_slot,
    sanctuary_mode: axes.sanctuary_mode,
    know_how_override: axes.know_how_override,
    requireCoherent: constraints.requireCoherent,
  });

  if (axes.board.length === 0) errors.push('Select at least 1 board.');
  if (axes.turn_order.length === 0) errors.push('Select at least 1 turn structure.');
  if (moveSteps.length === 0) errors.push('Select at least 1 move-steps value.');
  if (powerUse.length === 0) errors.push('Select at least 1 power-activation mode.');
  if (axes.hazards.length === 0) errors.push('Select at least 1 hazard profile.');
  if (axes.void_rule.length === 0) errors.push('Select at least 1 Void goal rule.');
  if (coupled.usesGoalSwap && goalSwap.length === 0) {
    errors.push('Select at least 1 Void goal swap mode when Optional goal swap is enabled.');
  }
  if (freshHex.length === 0) errors.push('Select at least 1 Fresh-hex scoring mode.');
  if (axes.hazard_move.length === 0) errors.push('Select at least 1 hazard movement rule.');
  if (coupled.usesLuck && coupled.nonSanctuaryLuckCount === 0) {
    errors.push('Select at least 1 non-Sanctuary Luck rework.');
  }
  if (axes.sanctuary_slot.length === 0) errors.push('Select at least 1 Sanctuary slot.');
  if (coupled.usesSanctuaryMode && axes.sanctuary_mode.length === 0) {
    errors.push('Select at least 1 Sanctuary scope when Sanctuary replaces a power.');
  }
  if (coupled.usesKnowHow && axes.know_how_override.length === 0) {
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

  if (axes.hazards.length > 0 && axes.void_rule.length > 0 && coupled.hazardVoidPairs === 0) {
    errors.push(
      'All selected Hazard × Void × Market combinations are incoherent. Enable Auto-replace, Draw-2-pick-1, or Blind Deck.',
    );
  }

  const totalConfigs =
    axes.board.length *
    axes.turn_order.length *
    coupled.hazardVoidPairs *
    axes.hazard_move.length *
    coupled.luckSanctuaryCombos *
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
    sanctuaryComboCount: coupled.sanctuaryComboCount,
    hazardVoidPairs: coupled.hazardVoidPairs,
    excludedIncoherentPairs: coupled.excludedIncoherentPairs,
    usesSanctuaryMode: coupled.usesSanctuaryMode,
    usesKnowHow: coupled.usesKnowHow,
    usesGoalSwap: coupled.usesGoalSwap,
    usesLuck: coupled.usesLuck,
    usesCreativityMode: coupled.usesCreativityMode,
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
}

export function sweepConfigDraftEqual(a: SweepConfig, b: SweepConfig): boolean {
  return normalizeSweepConfigForEquality(a) === normalizeSweepConfigForEquality(b);
}
