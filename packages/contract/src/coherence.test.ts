import { describe, expect, test } from 'vitest';
import {
  CANONICAL_ACTIVE_SANCTUARY_SCOPE,
  CANONICAL_NON_SANCTUARY_LUCK,
  CANONICAL_NON_SANCTUARY_PHILOSOPHY,
  computeDefenseSweepGridCounts,
  resolveCoupledDefenseAxes,
  resolveEffectiveLuck,
  resolveEffectivePhilosophy,
  resolveEffectiveSanctuaryMode,
  resolveEffectiveSanctuarySlot,
  validateDefenseCoherence,
} from './coherence';

describe('@lablife/contract DefenseSlot coherence helpers', () => {
  test('enforces canonical single-Sanctuary defaults across all 4 slots', () => {
    expect(CANONICAL_ACTIVE_SANCTUARY_SCOPE).toBe('self-or-perim');
    expect(CANONICAL_NON_SANCTUARY_LUCK).toBe('draw3-keep3');
    expect(CANONICAL_NON_SANCTUARY_PHILOSOPHY).toBe('discard-blind-top');

    expect(resolveEffectiveSanctuarySlot('deviance')).toBe('know-how');
    expect(resolveEffectiveSanctuarySlot(undefined)).toBe('know-how');
    expect(resolveEffectiveSanctuarySlot('philosophy')).toBe('philosophy');

    expect(resolveEffectiveLuck('luck', 'draw2-keep3')).toBe('sanctuary');
    expect(resolveEffectiveLuck('luck', undefined)).toBe('sanctuary');
    expect(resolveEffectivePhilosophy('philosophy', 'keep-goal-hand')).toBe('sanctuary');
    expect(resolveEffectivePhilosophy('philosophy', undefined)).toBe('sanctuary');

    for (const slot of ['none', 'know-how', 'philosophy'] as const) {
      expect(resolveEffectiveLuck(slot, 'sanctuary')).toBe('draw3-keep3');
      expect(resolveEffectiveLuck(slot, undefined)).toBe('draw3-keep3');
      expect(resolveEffectiveLuck(slot, 'replace-hand')).toBe('replace-hand');
    }
    for (const slot of ['none', 'know-how', 'luck'] as const) {
      expect(resolveEffectivePhilosophy(slot, 'sanctuary')).toBe('discard-blind-top');
      expect(resolveEffectivePhilosophy(slot, undefined)).toBe('discard-blind-top');
      expect(resolveEffectivePhilosophy(slot, 'discard-draw2-pick1')).toBe('discard-draw2-pick1');
    }

    expect(resolveEffectiveSanctuaryMode('none', 'card-only')).toBe('none');
    expect(resolveEffectiveSanctuaryMode('know-how', 'none')).toBe('self-or-perim');
    expect(resolveEffectiveSanctuaryMode('luck', undefined)).toBe('self-or-perim');
    expect(resolveEffectiveSanctuaryMode('philosophy', 'self-and-perimeter')).toBe(
      'self-and-perim',
    );
  });

  test('resolveCoupledDefenseAxes resolves all 4 defense axes together', () => {
    expect(
      resolveCoupledDefenseAxes({
        sanctuary_slot: 'philosophy',
        sanctuary_mode: 'none',
        luck: 'sanctuary',
        philosophy_mode: 'keep-goal-hand',
      }),
    ).toEqual({
      sanctuary_slot: 'philosophy',
      sanctuary_mode: 'self-or-perim',
      luck: 'draw3-keep3',
      philosophy_mode: 'sanctuary',
    });

    expect(
      resolveCoupledDefenseAxes({
        sanctuary_slot: 'none',
        sanctuary_mode: 'card-only',
        luck: 'draw2-keep3',
        philosophy_mode: 'discard-draw1-hand',
      }),
    ).toEqual({
      sanctuary_slot: 'none',
      sanctuary_mode: 'none',
      luck: 'draw2-keep3',
      philosophy_mode: 'discard-draw1-hand',
    });
  });

  test('validateDefenseCoherence lifts valid assignments and rejects every illegal combo', () => {
    expect(
      validateDefenseCoherence({
        sanctuary_slot: 'know-how',
        sanctuary_mode: 'self-or-card',
        luck: 'draw2-keep3',
        philosophy_mode: 'discard-draw2-pick1',
      }),
    ).toEqual({
      ok: true,
      defense: {
        slot: 'know-how',
        sanctuary: 'self-or-card',
        luck: 'draw2-keep3',
        philosophy: 'discard-draw2-pick1',
      },
    });

    expect(validateDefenseCoherence({ sanctuary_slot: 'none' })).toEqual({
      ok: true,
      defense: {
        slot: 'none',
        luck: 'draw3-keep3',
        philosophy: 'discard-blind-top',
      },
    });

    expect(
      validateDefenseCoherence({ sanctuary_slot: 'luck', sanctuary_mode: 'card-only' }),
    ).toEqual({
      ok: true,
      defense: {
        slot: 'luck',
        sanctuary: 'card-only',
        philosophy: 'discard-blind-top',
      },
    });

    expect(
      validateDefenseCoherence({ sanctuary_slot: 'philosophy', sanctuary_mode: 'self-and-card' }),
    ).toEqual({
      ok: true,
      defense: {
        slot: 'philosophy',
        sanctuary: 'self-and-card',
        luck: 'draw3-keep3',
      },
    });

    const unexpected = validateDefenseCoherence({
      sanctuary_slot: 'none',
      sanctuary_mode: 'card-only',
    });
    expect(unexpected.ok).toBe(false);
    if (!unexpected.ok) {
      expect(unexpected.violations.map((v) => v.code)).toEqual(['UNEXPECTED_SANCTUARY_SCOPE']);
    }

    const missing = validateDefenseCoherence({
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'none',
    });
    expect(missing.ok).toBe(false);
    if (!missing.ok) {
      expect(missing.violations.map((v) => v.code)).toEqual(['MISSING_SANCTUARY_SCOPE']);
    }

    const dualLuck = validateDefenseCoherence({
      sanctuary_slot: 'know-how',
      luck: 'sanctuary',
    });
    expect(dualLuck.ok).toBe(false);
    if (!dualLuck.ok) {
      expect(dualLuck.violations.map((v) => v.code)).toEqual(['LUCK_SANCTUARY_CONFLICT']);
    }

    const luckNonSanc = validateDefenseCoherence({
      sanctuary_slot: 'luck',
      luck: 'replace-hand',
    });
    expect(luckNonSanc.ok).toBe(false);
    if (!luckNonSanc.ok) {
      expect(luckNonSanc.violations.map((v) => v.code)).toEqual(['LUCK_SANCTUARY_CONFLICT']);
    }

    const philConflict = validateDefenseCoherence({
      sanctuary_slot: 'philosophy',
      philosophy_mode: 'keep-goal-hand',
    });
    expect(philConflict.ok).toBe(false);
    if (!philConflict.ok) {
      expect(philConflict.violations.map((v) => v.code)).toEqual(['PHILOSOPHY_SANCTUARY_CONFLICT']);
    }

    const retired = validateDefenseCoherence({ sanctuary_slot: 'deviance' });
    expect(retired.ok).toBe(false);
    if (!retired.ok) {
      expect(retired.violations.map((v) => v.code)).toEqual(['INVALID_AXIS_VALUE']);
    }

    const badSubAxes = validateDefenseCoherence({
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'bogus',
      luck: 'bogus',
      philosophy_mode: 'bogus',
    });
    expect(badSubAxes.ok).toBe(false);
    if (!badSubAxes.ok) {
      expect(badSubAxes.violations.map((v) => v.code)).toEqual([
        'INVALID_AXIS_VALUE',
        'INVALID_AXIS_VALUE',
        'INVALID_AXIS_VALUE',
      ]);
    }

    const noneWithSentinels = validateDefenseCoherence({
      sanctuary_slot: 'none',
      sanctuary_mode: 'card-only',
      luck: 'sanctuary',
      philosophy_mode: 'sanctuary',
    });
    expect(noneWithSentinels.ok).toBe(false);
    if (!noneWithSentinels.ok) {
      expect(noneWithSentinels.violations.map((v) => v.code)).toEqual([
        'UNEXPECTED_SANCTUARY_SCOPE',
        'LUCK_SANCTUARY_CONFLICT',
        'PHILOSOPHY_SANCTUARY_CONFLICT',
      ]);
    }

    const khWithPhilSanc = validateDefenseCoherence({
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'card-only',
      luck: 'draw2-keep3',
      philosophy_mode: 'sanctuary',
    });
    expect(khWithPhilSanc.ok).toBe(false);
    if (!khWithPhilSanc.ok) {
      expect(khWithPhilSanc.violations.map((v) => v.code)).toEqual([
        'PHILOSOPHY_SANCTUARY_CONFLICT',
      ]);
    }

    const luckAllBad = validateDefenseCoherence({
      sanctuary_slot: 'luck',
      sanctuary_mode: 'none',
      luck: 'draw2-keep3',
      philosophy_mode: 'sanctuary',
    });
    expect(luckAllBad.ok).toBe(false);
    if (!luckAllBad.ok) {
      expect(luckAllBad.violations.map((v) => v.code)).toEqual([
        'MISSING_SANCTUARY_SCOPE',
        'LUCK_SANCTUARY_CONFLICT',
        'PHILOSOPHY_SANCTUARY_CONFLICT',
      ]);
    }

    const philAllBad = validateDefenseCoherence({
      sanctuary_slot: 'philosophy',
      sanctuary_mode: 'none',
      luck: 'sanctuary',
      philosophy_mode: 'keep-goal-hand',
    });
    expect(philAllBad.ok).toBe(false);
    if (!philAllBad.ok) {
      expect(philAllBad.violations.map((v) => v.code)).toEqual([
        'MISSING_SANCTUARY_SCOPE',
        'PHILOSOPHY_SANCTUARY_CONFLICT',
        'LUCK_SANCTUARY_CONFLICT',
      ]);
    }

    expect(resolveEffectiveSanctuaryMode('know-how', 'bogus')).toBe('self-or-perim');
    expect(resolveEffectiveLuck('know-how', 'bogus')).toBe('draw3-keep3');
    expect(resolveEffectivePhilosophy('know-how', 'bogus')).toBe('discard-blind-top');
    expect(resolveEffectiveSanctuarySlot('bogus')).toBe('know-how');
  });

  test('computeDefenseSweepGridCounts matches exact 107-state DefenseSlot cardinality', () => {
    const full = computeDefenseSweepGridCounts({
      sanctuary_slot: ['none', 'know-how', 'luck', 'philosophy'],
      sanctuary_mode: [
        'none',
        'self-or-perim',
        'self-and-perim',
        'card-only',
        'self-or-card',
        'self-and-card',
      ],
      luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand', 'sanctuary'],
      philosophy_mode: [
        'discard-blind-top',
        'discard-draw2-pick1',
        'discard-draw1-hand',
        'keep-goal-hand',
        'sanctuary',
      ],
    });
    expect(full).toEqual({
      defenseComboCount: 107,
      activeSanctuaryScopeCount: 5,
      nonSanctuaryLuckCount: 3,
      nonSanctuaryPhilosophyCount: 4,
      usesSanctuaryMode: true,
      usesLuck: true,
      usesPhilosophy: true,
    });

    const luckOnly = computeDefenseSweepGridCounts({
      sanctuary_slot: ['luck'],
      sanctuary_mode: ['card-only', 'self-or-card'],
      luck: ['sanctuary'],
      philosophy_mode: ['discard-blind-top', 'keep-goal-hand'],
    });
    expect(luckOnly.defenseComboCount).toBe(4);
    expect(luckOnly.usesSanctuaryMode).toBe(true);
    expect(luckOnly.usesLuck).toBe(false);
    expect(luckOnly.usesPhilosophy).toBe(true);
  });
});
