import { describe, expect, it } from 'vitest';
import { DEFAULT_SWEEP_CONFIG, type SweepConfig } from './sweepSchemas';
import { computeBoardWeightSplit, computeSweepStats, sweepConfigDraftEqual } from './sweepStats';

const SMALL_VALID_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-31T00:00:00Z',
  updatedBy: 'test',
  axes: {
    board: ['open'],
    hazard_move: ['stop'],
    fresh_hex: ['off'],
    goal_swap: ['draw2-pick1'],
    sanctuary_slot: ['none'],
    sanctuary_mode: ['self-or-perim'],
    luck: ['draw3-keep3'],
    philosophy_mode: ['discard-blind-top'],
    command: ['canon5'],
    stealth_mode: ['white-only'],
    charm_mode: ['flip-only'],
    chapters_mode: ['off'],
    side_hustle_mode: ['off'],
    greed_reinvention: ['on'],
  },
  targetRange: { min: 12, max: 34, coarseStep: 3 },
  constraints: { requireCoherent: true },
  sampler: { maxCellN: 120, frontierAlpha: 0.55, openWeight: 0.8, batchGames: 1900 },
};

describe('sweepStats validation, guardrails, board weights, and draft equality', () => {
  it('reports specific validation errors for every empty axis and invalid target range bound', () => {
    const emptyAxes = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        board: [],
        hazard_move: [],
        fresh_hex: [],
        goal_swap: [],
        sanctuary_slot: [],
        sanctuary_mode: [],
        luck: [],
        philosophy_mode: [],
        command: [],
        stealth_mode: [],
        charm_mode: [],
        chapters_mode: [],
        side_hustle_mode: [],
        greed_reinvention: [],
      },
      targetRange: { min: 2, max: 55, coarseStep: 3 },
    });

    expect(emptyAxes.validationErrors).toEqual(
      expect.arrayContaining([
        'Select at least 1 board.',
        'Select at least 1 hazard movement rule.',
        'Select at least 1 Sanctuary slot.',
        'Select at least 1 Command rule.',
        'Minimum target must be an integer between 3 and 50.',
        'Maximum target must be an integer between 3 and 50.',
      ]),
    );

    // Conditional validation errors when sanctuary / luck / philosophy are active
    const conditionalErrors = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        sanctuary_slot: ['know-how'],
        sanctuary_mode: [],
        luck: [],
        philosophy_mode: [],
      },
      targetRange: { min: 10.5, max: 20.5, coarseStep: 3 },
    });
    expect(conditionalErrors.validationErrors).toEqual(
      expect.arrayContaining([
        'Select at least 1 Sanctuary scope when Sanctuary replaces a power.',
        'Select at least 1 non-Sanctuary Luck variant.',
        'Minimum target must be an integer between 3 and 50.',
        'Maximum target must be an integer between 3 and 50.',
      ]),
    );
  });

  it('defaults omitted optional axes and hits all 4 guardrail levels (ok, caution, heavy, massive)', () => {
    const omittedOptional = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        board: ['open'],
        hazard_move: ['stop'],
        sanctuary_slot: ['none'],
        sanctuary_mode: ['self-or-perim'],
        luck: ['draw3-keep3'],
        command: ['canon5'],
      },
    });
    expect(omittedOptional.totalConfigs).toBe(1);
    expect(omittedOptional.guardrail).toBe('ok');
    expect(omittedOptional.validationErrors).toEqual([]);

    // Base factor: 2 bd × 2 hm × 2 fh × 3 gs × (4 sm × 3 lk × 2 ph = 24) × 3 cm × 3 ca = 5,184 -> caution (> 5,000)
    const cautionCfg: SweepConfig = {
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        board: ['open', 'pm18'],
        hazard_move: ['stop', 'ricochet'],
        fresh_hex: ['off', 'once-per-turn'],
        goal_swap: ['blind-top', 'draw2-pick1', 'draw1-pick-hand'],
        sanctuary_slot: ['know-how'],
        sanctuary_mode: ['self-or-perim', 'self-and-perim', 'card-only', 'self-or-card'],
        luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
        philosophy_mode: ['discard-blind-top', 'keep-goal-hand'],
        command: ['canon5', 'canon3', 'hijack3'],
        charm_mode: ['flip-only', 'peek-and-swap', 'flip-and-peek'],
      },
    };
    const cautionStats = computeSweepStats(cautionCfg);
    expect(cautionStats.totalConfigs).toBe(5_184);
    expect(cautionStats.guardrail).toBe('caution');

    // Multiply by 3 chapters -> 15,552 -> heavy (> 15,000, <= 30,000)
    const heavyStats = computeSweepStats({
      ...cautionCfg,
      axes: {
        ...cautionCfg.axes,
        chapters_mode: ['off', 'midlife-50', 'late-twist-66'],
      },
    });
    expect(heavyStats.totalConfigs).toBe(15_552);
    expect(heavyStats.guardrail).toBe('heavy');

    // Multiply by 2 greed_reinvention -> 31,104 -> massive (> 30,000)
    const massiveStats = computeSweepStats({
      ...cautionCfg,
      axes: {
        ...cautionCfg.axes,
        chapters_mode: ['off', 'midlife-50', 'late-twist-66'],
        greed_reinvention: ['off', 'on'],
      },
    });
    expect(massiveStats.totalConfigs).toBe(31_104);
    expect(massiveStats.guardrail).toBe('massive');
  });

  it('computes board weight splits for empty, single, non-open, and mixed open+playmat selections', () => {
    expect(computeBoardWeightSplit([], 0.8)).toEqual([]);
    expect(computeBoardWeightSplit(['pm18'], 0.8)).toEqual([{ board: 'pm18', pct: 100 }]);
    expect(computeBoardWeightSplit(['open'], 0.8)).toEqual([{ board: 'open', pct: 100 }]);
    expect(computeBoardWeightSplit(['open', 'pm18'], 0.75)).toEqual([
      { board: 'open', pct: 75 },
      { board: 'pm18', pct: 25 },
    ]);
  });

  it('checks sweepConfigDraftEqual ignoring array order, metadata, and omitted default optionals', () => {
    const reordered: SweepConfig = {
      ...DEFAULT_SWEEP_CONFIG,
      updatedAt: '2026-12-31T12:00:00Z',
      updatedBy: 'another-user',
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        board: [...DEFAULT_SWEEP_CONFIG.axes.board].toReversed(),
        luck: [...DEFAULT_SWEEP_CONFIG.axes.luck].toReversed(),
        stealth_mode: [...(DEFAULT_SWEEP_CONFIG.axes.stealth_mode ?? [])].toReversed(),
      },
    };
    expect(sweepConfigDraftEqual(DEFAULT_SWEEP_CONFIG, reordered)).toBe(true);

    // Omitted optional axes equal their explicit single-default arrays
    const withExplicitDefaults: SweepConfig = {
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        fresh_hex: ['off'],
        goal_swap: ['draw2-pick1'],
        philosophy_mode: ['discard-blind-top'],
        stealth_mode: ['white-only'],
        charm_mode: ['flip-only'],
        chapters_mode: ['off'],
        side_hustle_mode: ['off'],
        greed_reinvention: ['on'],
      },
    };
    expect(sweepConfigDraftEqual(SMALL_VALID_CONFIG, withExplicitDefaults)).toBe(true);

    // Genuine change is detected
    const changedSampler: SweepConfig = {
      ...DEFAULT_SWEEP_CONFIG,
      sampler: { ...DEFAULT_SWEEP_CONFIG.sampler, maxCellN: 240 },
    };
    expect(sweepConfigDraftEqual(DEFAULT_SWEEP_CONFIG, changedSampler)).toBe(false);
  });
});
