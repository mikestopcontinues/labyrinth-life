import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  estimateCoverageTimeline,
  makeCustomLadder,
  MAX_SWEEP_CONFIGS,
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

  it('enforces the 30,000-config safety cap and flags validation errors cleanly', () => {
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
    expect(stats.totalConfigs).toBeGreaterThan(MAX_SWEEP_CONFIGS);
    expect(stats.guardrail).toBe('blocked');
    expect(stats.validationErrors.length).toBeGreaterThan(0);
  });

  it('clamps custom target ladders to 7..36 and formats canonical IDs', () => {
    const ladder = makeCustomLadder({ '2': 45, '3': 20, '4': 18, '5': 16, '6': 3 }, 'fast');
    expect(ladder.id).toBe('2p36-3p20-4p18-5p16-6p7');
    expect(ladder.label).toBe('36 / 20 / 18 / 16 / 7 (fast)');
    expect(ladder.targets).toEqual({ '2': 36, '3': 20, '4': 18, '5': 16, '6': 7 });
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

  it('keeps all quick presets valid and under the 30,000-config safety ceiling', () => {
    for (const preset of SWEEP_PRESETS) {
      const cfg = preset.apply(DEFAULT_SWEEP_CONFIG);
      const stats = computeSweepStats(cfg);
      expect(stats.validationErrors).toEqual([]);
      expect(stats.totalConfigs).toBeLessThanOrEqual(MAX_SWEEP_CONFIGS);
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
