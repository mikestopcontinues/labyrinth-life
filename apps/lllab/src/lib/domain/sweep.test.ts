import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import { EDITABLE_AXES, formatRulesetLines, RULE_CATEGORIES } from './ruleset';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  DEFAULT_TARGET_RANGE,
  estimateCoverageTimeline,
  LAZY_SURROGATE_THRESHOLD,
  resolveTargetRange,
  SWEEP_AXIS_META,
  SWEEP_HAZARD_VALUES,
  SWEEP_PRESETS,
  SweepConfigSchema,
  SweepStatusSchema,
} from './sweep';

describe('sweep domain math & schemas', () => {
  it('computes exact configs for the default 3-board config', () => {
    const parsed = v.parse(SweepConfigSchema, DEFAULT_SWEEP_CONFIG);
    const stats = computeSweepStats(parsed);
    // 3 boards × 1 turn × 2 (hazards×void) × 3 move × 3 luck × (2 + 4 + 8 = 14) sanctuary × 3 command × 1 deck × 1 ladder
    expect(stats.sanctuaryComboCount).toBe(14);
    expect(stats.hazardVoidPairs).toBe(2);
    expect(stats.excludedIncoherentPairs).toBe(0);
    expect(stats.totalConfigs).toBe(3 * 1 * 2 * 3 * 3 * 14 * 3 * 1 * 1);
    expect(stats.totalCells).toBe(stats.totalConfigs * 4);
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
    expect(coherentStats.excludedIncoherentPairs).toBe(2);
    expect(coherentStats.hazardVoidPairs).toBe(6);

    const relaxedStats = computeSweepStats({
      ...withAllHazards,
      constraints: { requireCoherent: false },
    });
    expect(relaxedStats.excludedIncoherentPairs).toBe(0);
    expect(relaxedStats.hazardVoidPairs).toBe(8);
  });

  it('allows uncapped massive grids in Lazy Bayesian Surrogate mode without blocking', () => {
    const huge = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        turn_order: ['choice', 'move-first', 'play-then-move'] as const,
        hazards: [...SWEEP_HAZARD_VALUES],
        command: ['canon5', 'pos5', 'canon3', 'pos3', 'hijack3'] as const,
        deck_exhaustion: ['reshuffle', 'no-reshuffle-sd'] as const,
        power_use: ['mandatory', 'optional'] as const,
        fresh_hex: ['off', 'once-per-turn', 'exclude-turn-start'] as const,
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
        power_use: [...huge.axes.power_use],
        fresh_hex: [...huge.axes.fresh_hex],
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
    expect(valid.totalConfigs).toBe(3 * 1 * 2 * 3 * 3 * 14 * 3 * 1);
  });

  it('computes board weight splits and coverage timelines cleanly', () => {
    const split = computeBoardWeightSplit(['open', 'pm18', 'pm9'], 0.8);
    expect(split[0]).toEqual({ board: 'open', pct: 80 });
    expect(split[1]?.pct).toBeCloseTo(10, 4);

    const pmOnly = computeBoardWeightSplit(['pm18', 'pm9'], 0.8);
    expect(pmOnly.map((s) => s.pct)).toEqual([50, 50]);

    const timeline = estimateCoverageTimeline(2160, 180, 10);
    expect(timeline.usingFallbackRate).toBe(false);
    expect(timeline.roughMap).toBe('2.9h');
    expect(timeline.solidConf).toBe('8.6h');
  });

  it('expands v10 optional axes accurately and collapses goal_swap under auto-replace', () => {
    const v10 = v.parse(SweepConfigSchema, {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        turn_order: ['choice', 'play-then-move'],
        luck: ['draw3-keep3', 'top-deck-power'],
        command: ['canon5', 'pos5', 'hijack3'],
        move_steps: ['5'],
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
      3 * // board
        2 * // turn_order
        4 * // hazardVoidPairs (3 optional-swap + 1 auto-replace)
        3 * // hazard_move
        2 * // luck
        14 * // sanctuaryComboCount
        3 * // command
        1 * // deck_exhaustion
        1 * // move_steps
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

  it('keeps SWEEP_AXIS_META and EDITABLE_AXES strictly aligned with RULE_CATEGORIES order', () => {
    const canonicalAxes = RULE_CATEGORIES.flatMap((c) => c.axes);
    const editableWithoutMoveSteps = EDITABLE_AXES.map((a) => a.key).filter(
      (k) => k !== 'move_steps',
    );
    expect(editableWithoutMoveSteps).toEqual(canonicalAxes);

    const sweepAxes = SWEEP_AXIS_META.map((a) => a.key);
    expect(sweepAxes).toEqual(canonicalAxes.filter((k) => k !== 'target_offset'));

    const lines = formatRulesetLines({
      board: 'open',
      turn_order: 'choice',
      power_use: 'optional',
      fresh_hex: 'exclude-turn-start',
      hazards: 'physical-only',
      hazard_move: 'ricochet-walls-stop-void',
      void_rule: 'optional-swap',
      goal_swap: 'crossroads3',
      luck: 'draw3-keep3',
      command: 'canon3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      know_how_override: '',
      deck_exhaustion: 'reshuffle',
      rules_weight: 2.35,
    });
    expect(lines.turn.map((t) => t.text)).toEqual([
      'Open',
      'Choice',
      'Optional power',
      'Exclude start',
    ]);
    expect(lines.hazardsVoid.map((t) => t.text)).toEqual([
      '0 / −1 / −1',
      'Bounce / Stop',
      'Optional swap',
      'Crossroads (3)',
    ]);
    expect(lines.powersEndgame.map((t) => t.text)).toEqual([
      'Draw 3, keep 3',
      'Free Path (3)',
      'Know-How · Self & Ring',
      'Reshuffle',
    ]);
  });

  it('enforces Wave-B coherence (Luck=Sanctuary, OpenMarket x Crossroads3, Creativity x OpenMarket)', () => {
    const waveB = v.parse(SweepConfigSchema, {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        board: ['open', 'pm9'],
        turn_order: ['choice'],
        hazards: ['physical-only'],
        void_rule: ['optional-swap'],
        hazard_move: ['stop', 'ricochet'],
        luck: ['draw2-keep3', 'sanctuary'],
        sanctuary_slot: ['know-how', 'luck'],
        sanctuary_mode: ['self-or-perim'],
        know_how_override: ['remove-only'],
        command: ['hijack3'],
        deck_exhaustion: ['reshuffle'],
        move_steps: ['5'],
        power_use: ['optional'],
        fresh_hex: ['once-per-turn'],
        goal_swap: ['draw2-pick1', 'crossroads3'],
        market_mode: ['blind-deck', 'open-3'],
        chapters_mode: ['off', 'three-act-33-66'],
        side_hustle_mode: ['off', 'luck-only'],
        greed_reinvention: ['off', 'on'],
        last_lap_finale: ['off', 'on'],
        mid_stride_play: ['off', 'on'],
        creativity_mode: ['board-only', 'board-or-market'],
        faith_mode: ['own-goal-only'],
        two_player_mode: ['standard', 'twin-explorers-sum'],
      },
    });
    const stats = computeSweepStats(waveB);
    expect(stats.validationErrors).toEqual([]);
    // Hazard/Market pairs: blind-deck x {draw2-pick1, crossroads3} x 1 + open-3 x {draw2-pick1} x 2 = 4
    expect(stats.hazardVoidPairs).toBe(4);
    expect(stats.excludedIncoherentPairs).toBe(1);
    // 2 boards x 1 turn x 4 hv x 2 hm x 2 luckSanc x 1 cmd x 1 deck x 1 ms x 1 pu x 1 fh x 2^6 = 2048
    expect(stats.totalConfigs).toBe(2048);
    expect(stats.totalCells).toBe(2048 * 4);
    expect(stats.usesLuck).toBe(true);
    expect(stats.usesCreativityMode).toBe(true);

    const luckSancOnly = computeSweepStats({
      ...waveB,
      axes: {
        ...waveB.axes,
        sanctuary_slot: ['luck'],
        luck: [],
        market_mode: ['blind-deck'],
      },
    });
    expect(luckSancOnly.validationErrors).toEqual([]);
    expect(luckSancOnly.usesLuck).toBe(false);
    expect(luckSancOnly.usesCreativityMode).toBe(false);
  });
});
