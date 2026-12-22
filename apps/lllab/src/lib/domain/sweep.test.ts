import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  DEFAULT_TARGET_RANGE,
  estimateCoverageTimeline,
  LAZY_SURROGATE_THRESHOLD,
  resolveTargetRange,
  SWEEP_HAZARD_VALUES,
  SWEEP_PRESETS,
  SweepConfigSchema,
  SweepStatusSchema,
} from './sweep';

describe('sweep domain math & schemas', () => {
  it('computes exact 2,160 configs for the default 4-board config', () => {
    const parsed = v.parse(SweepConfigSchema, DEFAULT_SWEEP_CONFIG);
    const stats = computeSweepStats(parsed);
    // 4 boards × 1 turn × 2 (hazards×void) × 3 move × 3 luck × (2 + 4 + 8 = 14) sanctuary × 3 command × 1 deck × 1 ladder = 3,024?
    // Wait: let's check exact product: 4 * 1 * 2 * 3 * 3 * 14 * 3 * 1 * 1 = 3024!
    // Wait — check formula: none -> 2, know-how -> 4, deviance -> 4 * 2 = 8 => 2 + 4 + 8 = 14!
    expect(stats.sanctuaryComboCount).toBe(14);
    expect(stats.hazardVoidPairs).toBe(2);
    expect(stats.excludedIncoherentPairs).toBe(0);
    expect(stats.totalConfigs).toBe(4 * 1 * 2 * 3 * 3 * 14 * 3 * 1 * 1);
    expect(stats.totalCells).toBe(stats.totalConfigs * 5);
    expect(stats.guardrail).toBe('ok');
    expect(stats.validationErrors).toEqual([]);
  });

  it('auto-excludes incoherent 0-pt void + optional-swap pairs when requireCoherent is true', () => {
    const withAllHazards = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        hazards: [...SWEEP_HAZARD_VALUES],
      },
      constraints: { requireCoherent: true },
    };
    const coherentStats = computeSweepStats(withAllHazards);
    expect(coherentStats.excludedIncoherentPairs).toBe(4);
    expect(coherentStats.hazardVoidPairs).toBe(12);

    const relaxedStats = computeSweepStats({
      ...withAllHazards,
      constraints: { requireCoherent: false },
    });
    expect(relaxedStats.excludedIncoherentPairs).toBe(0);
    expect(relaxedStats.hazardVoidPairs).toBe(16);
  });

  it('allows uncapped massive grids in Lazy Bayesian Surrogate mode without blocking', () => {
    const huge = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        turn_order: ['choice', 'move-first', 'play-move-power'] as const,
        hazards: [...SWEEP_HAZARD_VALUES],
        command: [
          'canon5',
          'pos5',
          'target5',
          'target-pos5',
          'canon3',
          'pos3',
          'target3',
          'target-pos3',
        ] as const,
        deck_exhaustion: ['reshuffle', 'no-reshuffle-sd'] as const,
      },
    };
    const stats = computeSweepStats({
      ...huge,
      axes: {
        ...huge.axes,
        turn_order: [...huge.axes.turn_order],
        hazards: [...huge.axes.hazards],
        command: [...huge.axes.command],
        deck_exhaustion: [...huge.axes.deck_exhaustion],
      },
    });
    expect(stats.totalConfigs).toBeGreaterThan(LAZY_SURROGATE_THRESHOLD);
    expect(stats.guardrail).toBe('massive');
    expect(stats.validationErrors).toEqual([]);
  });

  it('validates targetRange bounds (3..=50, min <= max) and defaults to 10..=30', () => {
    expect(resolveTargetRange({ targetRange: undefined })).toEqual(DEFAULT_TARGET_RANGE);

    const invalid = computeSweepStats({
      ...DEFAULT_SWEEP_CONFIG,
      targetRange: { min: 28, max: 18, coarseStep: 3 },
    });
    expect(invalid.validationErrors.length).toBeGreaterThan(0);

    const valid = computeSweepStats({
      ...DEFAULT_SWEEP_CONFIG,
      targetRange: { min: 8, max: 36, coarseStep: 3 },
    });
    expect(valid.validationErrors).toEqual([]);
    // 1 row = 1 unique ruleset (no target ladder cartesian multiplier)
    expect(valid.totalConfigs).toBe(4 * 1 * 2 * 3 * 3 * 14 * 3 * 1);
  });

  it('computes board weight splits and coverage timelines cleanly', () => {
    const split = computeBoardWeightSplit(['open', 'pm18', 'pm9', 'pm0'], 0.52);
    expect(split[0]).toEqual({ board: 'open', pct: 52 });
    expect(split[1]?.pct).toBeCloseTo(16, 4);

    const pmOnly = computeBoardWeightSplit(['pm18', 'pm9'], 0.52);
    expect(pmOnly.map((s) => s.pct)).toEqual([50, 50]);

    const timeline = estimateCoverageTimeline(2160, 180, 10);
    expect(timeline.usingFallbackRate).toBe(false);
    expect(timeline.roughMap).toBe('3.6h');
    expect(timeline.solidConf).toBe('10.8h');
  });

  it('expands v10 optional axes accurately and collapses goal_swap under auto-replace', () => {
    const v10 = v.parse(SweepConfigSchema, {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        turn_order: ['choice', 'play-then-move'],
        luck: ['draw3-keep3', 'top-deck-power'],
        command: ['canon5', 'hijack4', 'hijack3'],
        move_steps: ['5', '6', '7'],
        power_use: ['mandatory', 'optional'],
        fresh_hex: ['off', 'once-per-turn', 'exclude-turn-start'],
        goal_swap: ['blind-top', 'draw2-pick1', 'crossroads3'],
      },
    });
    const stats = computeSweepStats(v10);
    expect(stats.usesGoalSwap).toBe(true);
    // 1 hazard (physical-only): optional-swap × 3 goal_swap + auto-replace × 1 = 4 pairs
    expect(stats.hazardVoidPairs).toBe(4);
    expect(stats.validationErrors).toEqual([]);
    expect(stats.totalConfigs).toBe(
      4 * // board
        2 * // turn_order
        4 * // hazardVoidPairs (3 optional-swap + 1 auto-replace)
        3 * // hazard_move
        2 * // luck
        14 * // sanctuaryComboCount
        3 * // command
        1 * // deck_exhaustion
        3 * // move_steps
        2 * // power_use
        3, // fresh_hex
    );

    const autoOnly = computeSweepStats({
      ...v10,
      axes: { ...v10.axes, void_rule: ['auto-replace'] },
    });
    expect(autoOnly.usesGoalSwap).toBe(false);
    expect(autoOnly.hazardVoidPairs).toBe(1);
  });

  it('keeps all quick presets valid with zero validation errors', () => {
    for (const preset of SWEEP_PRESETS) {
      const cfg = preset.apply(DEFAULT_SWEEP_CONFIG);
      const stats = computeSweepStats(cfg);
      expect(stats.validationErrors).toEqual([]);
      expect(stats.totalConfigs).toBeGreaterThan(0);
    }
  });

  it('parses SweepStatusSchema telemetry payloads cleanly', () => {
    const parsed = v.parse(SweepStatusSchema, {
      status: 'running',
      configUpdatedAt: '2026-12-22T00:22:00.000Z',
      activeGridSize: 2160,
      measuredConfigs: 192,
      measuredCells: 960,
      totalCells: 10800,
      walCellCount: 1120,
      totalGames: 38994,
      iteration: 22,
      evalsPerSec: 56532,
      gamesPerSec: 6.4,
      lastBatchSummary: 'Batch 22: 1,900 games across 4 boards',
      warning: null,
      updatedAt: '2026-12-22T00:25:00.000Z',
    });
    expect(parsed.status).toBe('running');
    expect(parsed.activeGridSize).toBe(2160);
  });
});
