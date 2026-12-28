import { describe, expect, it } from 'vitest';
import { DEFAULT_SWEEP_CONFIG, type SweepConfig } from './sweepSchemas';
import { computeBoardWeightSplit, computeSweepStats, sweepConfigDraftEqual } from './sweepStats';

const SMALL_VALID_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-27T00:00:00Z',
  updatedBy: 'test',
  axes: {
    board: ['open'],
    turn_order: ['choice'],
    hazards: ['physical-only'],
    void_rule: ['optional-swap'],
    hazard_move: ['stop'],
    luck: ['draw3-keep3'],
    sanctuary_slot: ['none'],
    sanctuary_mode: ['perim-only'],
    know_how_override: ['remove-only'],
    command: ['canon5'],
    deck_exhaustion: ['reshuffle'],
    move_steps: ['5'],
    power_use: ['mandatory'],
    fresh_hex: ['off'],
    goal_swap: ['blind-top'],
  },
  targetRange: { min: 12, max: 28, coarseStep: 3 },
  constraints: { requireCoherent: true },
  sampler: { maxCellN: 120, frontierAlpha: 0.55, openWeight: 0.8, batchGames: 1900 },
};

describe('sweepStats validation, guardrails, board weights, and draft equality', () => {
  it('reports specific validation errors for every empty axis and invalid target range bound', () => {
    const emptyAxes = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        board: [],
        turn_order: [],
        hazards: [],
        void_rule: [],
        hazard_move: [],
        luck: [],
        sanctuary_slot: [],
        sanctuary_mode: [],
        know_how_override: [],
        command: [],
        deck_exhaustion: [],
        move_steps: [],
        power_use: [],
        fresh_hex: [],
        goal_swap: [],
      },
      targetRange: { min: 2, max: 55, coarseStep: 3 },
    });

    expect(emptyAxes.validationErrors).toEqual(
      expect.arrayContaining([
        'Select at least 1 board.',
        'Select at least 1 turn structure.',
        'Select at least 1 move-steps value.',
        'Select at least 1 power-activation mode.',
        'Select at least 1 hazard profile.',
        'Select at least 1 Void goal rule.',
        'Select at least 1 Fresh-hex scoring mode.',
        'Select at least 1 hazard movement rule.',
        'Select at least 1 Sanctuary slot.',
        'Select at least 1 Command rule.',
        'Select at least 1 empty-deck rule.',
        'Minimum target must be an integer between 3 and 50.',
        'Maximum target must be an integer between 3 and 50.',
      ]),
    );

    // Conditional validation errors when optional-swap / sanctuary / know-how / luck are active
    const conditionalErrors = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        void_rule: ['optional-swap'],
        goal_swap: [],
        sanctuary_slot: ['deviance'],
        sanctuary_mode: [],
        know_how_override: [],
        luck: ['sanctuary'],
      },
      targetRange: { min: 10.5, max: 20.5, coarseStep: 3 },
    });
    expect(conditionalErrors.validationErrors).toEqual(
      expect.arrayContaining([
        'Select at least 1 Void goal swap mode when Optional goal swap is enabled.',
        'Select at least 1 non-Sanctuary Luck rework.',
        'Select at least 1 Sanctuary scope when Sanctuary replaces a power.',
        'Select at least 1 Know-How rule when Know-How remains in the deck.',
        'Minimum target must be an integer between 3 and 50.',
        'Maximum target must be an integer between 3 and 50.',
      ]),
    );
  });

  it('reports an error when all selected Hazard x Void x Market combinations are incoherent', () => {
    const zeroPairsVoid = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        hazards: ['canonical'],
        void_rule: ['optional-swap'],
      },
      constraints: { requireCoherent: true },
    });
    expect(zeroPairsVoid.hazardVoidPairs).toBe(0);
    expect(zeroPairsVoid.excludedIncoherentPairs).toBe(1);
    expect(zeroPairsVoid.validationErrors).toContain(
      'All selected Hazard × Void × Market combinations are incoherent. Enable Auto-replace, Draw-2-pick-1, or Blind Deck.',
    );

    const zeroPairsMarket = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        void_rule: ['optional-swap'],
        goal_swap: ['crossroads3'],
        market_mode: ['open-3'],
      },
    });
    expect(zeroPairsMarket.hazardVoidPairs).toBe(0);
    expect(zeroPairsMarket.excludedIncoherentPairs).toBe(1);
    expect(zeroPairsMarket.validationErrors.length).toBeGreaterThan(0);
  });

  it('defaults omitted optional axes and hits all 4 guardrail levels (ok, caution, heavy, massive)', () => {
    const omittedOptional = computeSweepStats({
      ...SMALL_VALID_CONFIG,
      axes: {
        board: ['open'],
        turn_order: ['choice'],
        hazards: ['physical-only'],
        void_rule: ['optional-swap'],
        hazard_move: ['stop'],
        luck: ['draw3-keep3'],
        sanctuary_slot: ['none'],
        sanctuary_mode: ['perim-only'],
        know_how_override: ['remove-only'],
        command: ['canon5'],
        deck_exhaustion: ['reshuffle'],
      },
    });
    expect(omittedOptional.totalConfigs).toBe(1);
    expect(omittedOptional.guardrail).toBe('ok');
    expect(omittedOptional.validationErrors).toEqual([]);

    // Build exact config counts across guardrail boundaries:
    // Base factor with 2 boards x 3 turns x 2 hazMove x 3 luck x 4 sanctuary(deviance: 2 sm x 2 kh) x 3 cmd x 2 deck x 2 powerUse x 3 freshHex = 5184 -> caution (> 5000)
    const cautionCfg: SweepConfig = {
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        board: ['open', 'pm9'],
        turn_order: ['choice', 'move-first', 'play-then-move'],
        hazard_move: ['stop', 'ricochet'],
        luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
        sanctuary_slot: ['deviance'],
        sanctuary_mode: ['perim-only', 'self-and-perim'],
        know_how_override: ['remove-only', 'remove-and-draw'],
        command: ['canon5', 'pos5', 'hijack3'],
        deck_exhaustion: ['reshuffle', 'no-reshuffle-sd'],
        power_use: ['mandatory', 'optional'],
        fresh_hex: ['off', 'once-per-turn', 'exclude-turn-start'],
      },
    };
    const cautionStats = computeSweepStats(cautionCfg);
    expect(cautionStats.totalConfigs).toBe(5_184);
    expect(cautionStats.guardrail).toBe('caution');

    // Multiply by 3 boards + 2 chapters -> 5184 * 3 / 2 * 2 = 15,552 -> heavy (> 15,000, <= 30,000)
    const heavyStats = computeSweepStats({
      ...cautionCfg,
      axes: {
        ...cautionCfg.axes,
        board: ['open', 'pm18', 'pm9'],
        chapters_mode: ['off', 'midlife-50'],
      },
    });
    expect(heavyStats.totalConfigs).toBe(15_552);
    expect(heavyStats.guardrail).toBe('heavy');

    // Multiply by 2 last_lap_finale -> 31,104 -> massive (> 30,000)
    const massiveStats = computeSweepStats({
      ...cautionCfg,
      axes: {
        ...cautionCfg.axes,
        board: ['open', 'pm18', 'pm9'],
        chapters_mode: ['off', 'midlife-50'],
        last_lap_finale: ['off', 'on'],
      },
    });
    expect(massiveStats.totalConfigs).toBe(31_104);
    expect(massiveStats.guardrail).toBe('massive');
  });

  it('computes board weight splits for empty, single, non-open, and mixed open+playmat selections', () => {
    expect(computeBoardWeightSplit([], 0.8)).toEqual([]);
    expect(computeBoardWeightSplit(['pm9'], 0.8)).toEqual([{ board: 'pm9', pct: 100 }]);
    expect(computeBoardWeightSplit(['open'], 0.8)).toEqual([{ board: 'open', pct: 100 }]);
    expect(computeBoardWeightSplit(['pm18', 'pm9'], 0.8)).toEqual([
      { board: 'pm18', pct: 50 },
      { board: 'pm9', pct: 50 },
    ]);
    expect(computeBoardWeightSplit(['open', 'pm9'], 0.75)).toEqual([
      { board: 'open', pct: 75 },
      { board: 'pm9', pct: 25 },
    ]);
  });

  it('checks sweepConfigDraftEqual ignoring array order, metadata, and omitted default optionals', () => {
    const reordered: SweepConfig = {
      ...DEFAULT_SWEEP_CONFIG,
      updatedAt: '2026-12-28T12:00:00Z',
      updatedBy: 'another-user',
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        board: [...DEFAULT_SWEEP_CONFIG.axes.board].toReversed(),
        luck: [...DEFAULT_SWEEP_CONFIG.axes.luck].toReversed(),
        market_mode: [...(DEFAULT_SWEEP_CONFIG.axes.market_mode ?? [])].toReversed(),
      },
    };
    expect(sweepConfigDraftEqual(DEFAULT_SWEEP_CONFIG, reordered)).toBe(true);

    // Omitted optional axes equal their explicit single-default arrays
    const withExplicitDefaults: SweepConfig = {
      ...SMALL_VALID_CONFIG,
      axes: {
        ...SMALL_VALID_CONFIG.axes,
        market_mode: ['blind-deck'],
        chapters_mode: ['off'],
        side_hustle_mode: ['off'],
        greed_reinvention: ['off'],
        last_lap_finale: ['off'],
        mid_stride_play: ['off'],
        creativity_mode: ['board-only'],
        faith_mode: ['own-goal-only'],
        two_player_mode: ['standard'],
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
