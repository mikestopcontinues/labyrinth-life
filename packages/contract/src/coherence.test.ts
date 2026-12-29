import { describe, expect, test } from 'vitest';
import {
  CANONICAL_NON_SANCTUARY_LUCK,
  computeCoupledSweepGridCounts,
  isOpenMarket,
  isZeroVoidHazard,
  resolveCoupledRulesetAxes,
  resolveEffectiveCreativityMode,
  resolveEffectiveGoalSwap,
  resolveEffectiveKnowHow,
  resolveEffectiveLuck,
  resolveEffectiveMarketMode,
  resolveEffectiveSanctuaryMode,
  validateRulesetCoherence,
} from './coherence';

describe('@lablife/contract canonical coherence helpers', () => {
  test('matches Rust canonical non-Sanctuary luck fallback (draw3-keep3) across all slots', () => {
    expect(CANONICAL_NON_SANCTUARY_LUCK).toBe('draw3-keep3');

    // When sanctuary_slot === 'luck', luck is forced to 'sanctuary'
    expect(resolveEffectiveLuck('luck', 'draw2-keep3')).toBe('sanctuary');
    expect(resolveEffectiveLuck('luck', 'sanctuary')).toBe('sanctuary');
    expect(resolveEffectiveLuck('luck', undefined)).toBe('sanctuary');

    // When sanctuary_slot !== 'luck' and luck === 'sanctuary', fallback is Rust's draw3-keep3
    for (const slot of ['none', 'deviance', 'know-how'] as const) {
      expect(resolveEffectiveLuck(slot, 'sanctuary')).toBe('draw3-keep3');
      expect(resolveEffectiveLuck(slot, undefined)).toBe('draw3-keep3');
      expect(resolveEffectiveLuck(slot, 'bogus')).toBe('draw3-keep3');
      expect(resolveEffectiveLuck(slot, 'draw2-keep3')).toBe('draw2-keep3');
      expect(resolveEffectiveLuck(slot, 'discard-and-draw')).toBe('replace-hand');
      expect(resolveEffectiveLuck(slot, 'top-deck-power')).toBe('top-deck-power');
    }
  });

  test('resolves Know-How override, Sanctuary mode, Market, GoalSwap, and Creativity coherently', () => {
    expect(resolveEffectiveKnowHow('know-how', 'remove-only')).toBe('');
    expect(resolveEffectiveKnowHow('know-how', 'remove-and-draw')).toBe('');
    expect(resolveEffectiveKnowHow('deviance', 'remove-only')).toBe('remove-only');
    expect(resolveEffectiveKnowHow('deviance', 'remove-and-draw')).toBe('remove-and-draw');
    expect(resolveEffectiveKnowHow('deviance', undefined)).toBe('remove-and-draw');
    expect(resolveEffectiveKnowHow('deviance', 'default')).toBe('remove-and-draw');
    expect(resolveEffectiveKnowHow('none', 'remove-and-draw')).toBe('remove-and-draw');
    expect(resolveEffectiveKnowHow('none', 'remove-only')).toBe('remove-only');
    expect(resolveEffectiveKnowHow('none', undefined)).toBe('remove-only');
    expect(resolveEffectiveKnowHow('luck', 'remove-and-draw')).toBe('remove-and-draw');
    expect(resolveEffectiveKnowHow('luck', undefined)).toBe('remove-only');

    expect(resolveEffectiveSanctuaryMode('none', 'perim-inhab')).toBe('none');
    expect(resolveEffectiveSanctuaryMode('deviance', 'none')).toBe('perim-only');
    expect(resolveEffectiveSanctuaryMode('deviance', undefined)).toBe('perim-only');
    expect(resolveEffectiveSanctuaryMode('deviance', 'bogus')).toBe('perim-only');
    expect(resolveEffectiveSanctuaryMode('deviance', 'perimeter-and-inhabitants')).toBe(
      'perim-inhab',
    );
    expect(resolveEffectiveSanctuaryMode('know-how', 'self-and-perim')).toBe('self-and-perim');

    expect(isZeroVoidHazard('canonical')).toBe(true);
    expect(isZeroVoidHazard('canon')).toBe(true);
    expect(isZeroVoidHazard('mismatch-only')).toBe(true);
    expect(isZeroVoidHazard('physical-only')).toBe(false);
    expect(isZeroVoidHazard('phys0')).toBe(false);
    expect(isZeroVoidHazard('all-three')).toBe(false);

    expect(resolveEffectiveMarketMode(undefined)).toBe('blind-deck');
    expect(resolveEffectiveMarketMode('open2')).toBe('open-2');
    expect(resolveEffectiveMarketMode('open-3')).toBe('open-3');
    expect(resolveEffectiveMarketMode('bogus')).toBe('blind-deck');
    expect(isOpenMarket('blind-deck')).toBe(false);
    expect(isOpenMarket(undefined)).toBe(false);
    expect(isOpenMarket('open2')).toBe(true);
    expect(isOpenMarket('open-3')).toBe(true);

    expect(resolveEffectiveGoalSwap('auto-replace', 'crossroads3', 'blind-deck')).toBe('blind-top');
    expect(resolveEffectiveGoalSwap('optional-swap', 'crossroads3', 'blind-deck')).toBe(
      'crossroads3',
    );
    expect(resolveEffectiveGoalSwap('optional-swap', 'crossroads3', 'open-2')).toBe('draw2-pick1');
    expect(resolveEffectiveGoalSwap('optional-swap', 'crossroads3', 'open-3')).toBe('draw2-pick1');
    expect(resolveEffectiveGoalSwap('optional-swap', 'draw2-pick1', 'open-3')).toBe('draw2-pick1');
    expect(resolveEffectiveGoalSwap('optional-swap', undefined)).toBe('blind-top');
    expect(resolveEffectiveGoalSwap('optional-swap', 'bogus')).toBe('blind-top');

    expect(resolveEffectiveCreativityMode('blind-deck', 'board-or-market')).toBe('board-only');
    expect(resolveEffectiveCreativityMode('open-2', 'board-or-market')).toBe('board-or-market');
    expect(resolveEffectiveCreativityMode('open3', 'board-or-market')).toBe('board-or-market');
    expect(resolveEffectiveCreativityMode('open-3', 'board-only')).toBe('board-only');
    expect(resolveEffectiveCreativityMode('open-3', undefined)).toBe('board-only');
  });

  test('resolveCoupledRulesetAxes resolves all 7 coupled outputs consistently', () => {
    expect(
      resolveCoupledRulesetAxes({
        void_rule: 'optional-swap',
        luck: 'sanctuary',
        sanctuary_slot: 'deviance',
        sanctuary_mode: 'none',
        know_how_override: undefined,
        goal_swap: 'crossroads3',
        market_mode: 'open-3',
        creativity_mode: 'board-or-market',
      }),
    ).toEqual({
      sanctuary_slot: 'deviance',
      sanctuary_mode: 'perim-only',
      luck: 'draw3-keep3',
      know_how_override: 'remove-and-draw',
      market_mode: 'open-3',
      goal_swap: 'draw2-pick1',
      creativity_mode: 'board-or-market',
    });

    expect(
      resolveCoupledRulesetAxes({
        void_rule: 'optional-swap',
        luck: 'draw2-keep3',
        sanctuary_slot: 'luck',
        sanctuary_mode: 'self-and-perim',
        know_how_override: undefined,
        goal_swap: 'crossroads3',
        market_mode: 'blind-deck',
        creativity_mode: 'board-or-market',
      }),
    ).toEqual({
      sanctuary_slot: 'luck',
      sanctuary_mode: 'self-and-perim',
      luck: 'sanctuary',
      know_how_override: 'remove-only',
      market_mode: 'blind-deck',
      goal_swap: 'crossroads3',
      creativity_mode: 'board-only',
    });

    expect(
      resolveCoupledRulesetAxes({
        void_rule: 'auto-replace',
        luck: 'sanctuary',
        sanctuary_slot: 'none',
        sanctuary_mode: 'perim-inhab',
        know_how_override: 'remove-and-draw',
        goal_swap: 'crossroads3',
        market_mode: 'blind-deck',
        creativity_mode: 'board-only',
      }),
    ).toEqual({
      sanctuary_slot: 'none',
      sanctuary_mode: 'none',
      luck: 'draw3-keep3',
      know_how_override: 'remove-and-draw',
      market_mode: 'blind-deck',
      goal_swap: 'blind-top',
      creativity_mode: 'board-only',
    });
  });

  test('validateRulesetCoherence enforces all 3 flat wire-config invariants', () => {
    expect(
      validateRulesetCoherence({
        devianceMode: 'sanctuary',
        knowHowMode: 'remove-only',
        luckMode: 'draw3-keep3',
        marketMode: 'open2',
        goalSwapMode: 'draw2-pick1',
        creativityMode: 'board-or-market',
      }),
    ).toEqual({ ok: true });

    const allThree = validateRulesetCoherence({
      devianceMode: 'sanctuary',
      knowHowMode: 'sanctuary',
      luckMode: 'sanctuary',
      marketMode: 'open3',
      goalSwapMode: 'crossroads3',
    });
    expect(allThree.ok).toBe(false);
    if (!allThree.ok) {
      expect(allThree.violations.map((v) => v.code)).toEqual([
        'MULTIPLE_SANCTUARY_SLOTS',
        'MARKET_AND_CROSSROADS_CONFLICT',
      ]);
      expect(allThree.violations[0]?.fields).toEqual(['devianceMode', 'knowHowMode', 'luckMode']);
    }

    const blindCreativity = validateRulesetCoherence({
      marketMode: 'blind-deck',
      creativityMode: 'board-or-market',
    });
    expect(blindCreativity.ok).toBe(false);
    if (!blindCreativity.ok) {
      expect(blindCreativity.violations.map((v) => v.code)).toEqual([
        'CREATIVITY_REQUIRES_OPEN_MARKET',
      ]);
    }
  });

  test('computeCoupledSweepGridCounts mirrors Rust CartesianSpace coupled factors', () => {
    const counts = computeCoupledSweepGridCounts({
      hazards: ['physical-only', 'canonical'],
      void_rule: ['optional-swap', 'auto-replace'],
      goal_swap: ['draw2-pick1', 'crossroads3'],
      market_mode: ['blind-deck', 'open-3'],
      creativity_mode: ['board-only', 'board-or-market'],
      luck: ['draw2-keep3', 'draw3-keep3', 'sanctuary'],
      sanctuary_slot: ['none', 'know-how', 'luck', 'deviance'],
      sanctuary_mode: ['perim-only', 'self-and-perim'],
      know_how_override: ['remove-only', 'remove-and-draw'],
      requireCoherent: true,
    });

    // Sanctuary slots:
    // - none: 2 kh, luckSanctuary = 2 * 2 = 4
    // - know-how: 2 sm, luckSanctuary = 2 * 2 = 4
    // - luck: 2 sm * 2 kh = 4, luckSanctuary = 4 (paired exclusively with luck=sanctuary)
    // - deviance: 2 sm * 2 kh = 4, luckSanctuary = 2 * 4 = 8
    expect(counts.sanctuaryComboCount).toBe(12);
    expect(counts.luckSanctuaryCombos).toBe(20);
    expect(counts.nonSanctuaryLuckCount).toBe(2);
    expect(counts.usesSanctuaryMode).toBe(true);
    expect(counts.usesKnowHow).toBe(true);
    expect(counts.usesGoalSwap).toBe(true);
    expect(counts.usesLuck).toBe(true);
    expect(counts.usesCreativityMode).toBe(true);

    // Hazard × Void × GoalSwap × Market × Creativity:
    // - (physical-only, optional-swap):
    //   - draw2-pick1 × (blind-deck: 1, open-3: 2) = 3
    //   - crossroads3 × (blind-deck: 1, open-3: conflict excluded) = 1 (+1 excluded)
    // - (physical-only, auto-replace): blind-top × (blind-deck: 1, open-3: 2) = 3
    // - (canonical, optional-swap): zero-void excluded (2 goal_swap entries excluded)
    // - (canonical, auto-replace): blind-top × (blind-deck: 1, open-3: 2) = 3
    expect(counts.hazardVoidPairs).toBe(10);
    expect(counts.excludedIncoherentPairs).toBe(3);

    // Empty goal_swap falls back to ['blind-top']
    const emptyGs = computeCoupledSweepGridCounts({
      hazards: ['physical-only'],
      void_rule: ['optional-swap'],
      goal_swap: [],
      market_mode: ['blind-deck'],
      creativity_mode: ['board-only'],
      luck: ['sanctuary'],
      sanctuary_slot: ['luck'],
      sanctuary_mode: [],
      know_how_override: [],
      requireCoherent: false,
    });
    expect(emptyGs.hazardVoidPairs).toBe(1);
    expect(emptyGs.luckSanctuaryCombos).toBe(1);
    expect(emptyGs.usesLuck).toBe(false);
    expect(emptyGs.usesCreativityMode).toBe(false);
  });
});
