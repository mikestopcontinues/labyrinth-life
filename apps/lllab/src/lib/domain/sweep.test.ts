import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import { EDITABLE_AXES, formatRulesetLines, RULE_CATEGORIES } from './ruleset';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  DEFAULT_TARGET_RANGE,
  LAZY_SURROGATE_THRESHOLD,
  resolveTargetRange,
  SWEEP_AXIS_META,
  SweepConfigSchema,
  SweepStatusSchema,
  type SweepConfig,
} from './sweep';

const COMPACT_V13_CONFIG: SweepConfig = {
  schemaVersion: 1,
  updatedAt: '2026-12-31T00:00:00Z',
  updatedBy: 'test',
  axes: {
    board: ['open', 'pm18'],
    hazard_move: ['stop', 'ricochet'],
    fresh_hex: ['off'],
    goal_swap: ['draw2-pick1'],
    sanctuary_slot: ['none', 'know-how', 'luck'],
    sanctuary_mode: ['self-or-perim', 'card-only'],
    luck: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    philosophy_mode: ['discard-blind-top', 'keep-goal-hand'],
    command: ['canon5', 'canon3', 'hijack3'],
    stealth_mode: ['white-only'],
    charm_mode: ['flip-only'],
    chapters_mode: ['off'],
    side_hustle_mode: ['off'],
    greed_reinvention: ['on'],
  },
  targetRange: { ...DEFAULT_TARGET_RANGE },
  constraints: { requireCoherent: true },
  sampler: { maxCellN: 120, frontierAlpha: 0.55, openWeight: 0.8, batchGames: 1900 },
};

describe('sweep domain math & schemas', () => {
  it('matches lablife-labd default 14-axis v13 SweepConfig exactly', () => {
    const parsed = v.parse(SweepConfigSchema, DEFAULT_SWEEP_CONFIG);
    const stats = computeSweepStats(parsed);
    expect(stats.validationErrors).toEqual([]);
    // 2 bd × 2 hm × 2 fh × 3 gs × (12 + 60 + 20 + 15 = 107 defense)
    // × 3 cm × 4 st × 3 ca × 4 ch × 4 sh × 2 gr = 2,958,336
    expect(stats.defenseComboCount).toBe(107);
    expect(stats.totalConfigs).toBe(2_958_336);
    expect(stats.totalCells).toBe(2_958_336 * 4);
    expect(stats.guardrail).toBe('massive');
  });

  it('computes exact defense slot cardinality for a compact v13 config', () => {
    const parsed = v.parse(SweepConfigSchema, COMPACT_V13_CONFIG);
    const stats = computeSweepStats(parsed);
    // none: 3 lk × 2 ph = 6; know-how: 2 sm × 3 lk × 2 ph = 12; luck: 2 sm × 2 ph = 4 => 22
    expect(stats.defenseComboCount).toBe(22);
    expect(stats.usesSanctuaryMode).toBe(true);
    expect(stats.usesLuck).toBe(true);
    expect(stats.usesPhilosophy).toBe(true);
    expect(stats.totalConfigs).toBe(2 * 2 * 1 * 1 * 22 * 3);
    expect(stats.totalCells).toBe(stats.totalConfigs * 4);
    expect(stats.guardrail).toBe('ok');
    expect(stats.validationErrors).toEqual([]);
  });

  it('allows uncapped massive grids in Lazy Bayesian Surrogate mode without blocking', () => {
    const huge: SweepConfig = {
      ...COMPACT_V13_CONFIG,
      axes: {
        ...COMPACT_V13_CONFIG.axes,
        fresh_hex: ['off', 'once-per-turn'],
        goal_swap: ['blind-top', 'draw2-pick1', 'draw1-pick-hand'],
        stealth_mode: ['white-only', 'white-or-same-card', 'same-card-only', 'local-teleport'],
        charm_mode: ['flip-only', 'peek-and-swap', 'flip-and-peek'],
        chapters_mode: ['off', 'midlife-50', 'late-twist-66', 'three-act-33-66'],
        side_hustle_mode: ['off', 'luck-only', 'know-how-only', 'greed-only'],
        greed_reinvention: ['off', 'on'],
      },
    };
    const stats = computeSweepStats(huge);
    expect(stats.totalConfigs).toBeGreaterThan(LAZY_SURROGATE_THRESHOLD);
    expect(stats.guardrail).toBe('massive');
    expect(stats.validationErrors).toEqual([]);
  });

  it('validates targetRange bounds (3..=50, min <= max) and defaults to 10..=34', () => {
    expect(resolveTargetRange({ targetRange: undefined })).toEqual(DEFAULT_TARGET_RANGE);
    expect(DEFAULT_TARGET_RANGE).toEqual({ min: 10, max: 34, coarseStep: 3 });

    const invalid = computeSweepStats({
      ...COMPACT_V13_CONFIG,
      targetRange: { min: 28, max: 18, coarseStep: 3 },
    });
    expect(invalid.validationErrors.length).toBeGreaterThan(0);

    const valid = computeSweepStats({
      ...COMPACT_V13_CONFIG,
      targetRange: { min: 8, max: 36, coarseStep: 3 },
    });
    expect(valid.validationErrors).toEqual([]);
    expect(valid.totalConfigs).toBe(2 * 2 * 1 * 1 * 22 * 3);
  });

  it('computes board weight splits cleanly', () => {
    const split = computeBoardWeightSplit(['open', 'pm18'], 0.8);
    expect(split[0]).toEqual({ board: 'open', pct: 80 });
    expect(split[1]?.pct).toBeCloseTo(20, 4);

    const pmOnly = computeBoardWeightSplit(['pm18'], 0.8);
    expect(pmOnly).toEqual([{ board: 'pm18', pct: 100 }]);
  });

  it('parses SweepStatusSchema telemetry payloads cleanly', () => {
    const parsed = v.parse(SweepStatusSchema, {
      status: 'running',
      configUpdatedAt: '2026-12-31T00:00:00.000Z',
      activeGridSize: 221_184,
      measuredConfigs: 1_158,
      measuredCells: 4_632,
      totalCells: 884_736,
      walCellCount: 1_268,
      totalGames: 3_804,
      iteration: 2,
      evalsPerSec: 154_502,
      gamesPerSec: 27.93,
      lastBatchSummary: 'Batch #2: 634 cells',
      warning: null,
      updatedAt: '2026-12-31T00:05:00.000Z',
    });
    expect(parsed.status).toBe('running');
    expect(parsed.activeGridSize).toBe(221_184);
  });

  it('keeps SWEEP_AXIS_META and EDITABLE_AXES strictly aligned with RULE_CATEGORIES order', () => {
    const canonicalAxes = RULE_CATEGORIES.flatMap((c) => c.axes);
    expect(EDITABLE_AXES.map((a) => a.key)).toEqual(canonicalAxes);
    expect(SWEEP_AXIS_META.map((a) => a.key)).toEqual(
      canonicalAxes.filter((k) => k !== 'target_offset'),
    );

    const lines = formatRulesetLines({
      board: 'open',
      hazard_move: 'ricochet',
      fresh_hex: 'once-per-turn',
      goal_swap: 'draw1-pick-hand',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-card',
      luck: 'draw3-keep3',
      philosophy_mode: 'discard-draw2-pick1',
      command: 'canon3',
      stealth_mode: 'white-or-same-card',
      charm_mode: 'flip-and-peek',
      chapters_mode: 'midlife-50',
      side_hustle_mode: 'know-how-only',
      greed_reinvention: 'on',
      rules_weight: 2.35,
    });
    expect(lines.turn.map((t) => t.text)).toEqual([
      'Open Table',
      'Bounce Both',
      'Once per Turn',
      'Midlife (50%)',
    ]);
    expect(lines.hazardsVoid.map((t) => t.text)).toEqual([
      'Draw 1, Pick Hand',
      'White or Same Card',
      'Flip & Peek',
    ]);
    expect(lines.powersEndgame.map((t) => t.text)).toEqual([
      'Know-How · Self & Card',
      'Draw 3, Keep 3',
      'Discard, Draw 2 Pick 1',
      'Canonical 3',
      'Know-How Only',
      'On',
    ]);
  });

  it('handles slot-coupled optional defense axes without counting sentinel values', () => {
    const luckOnly = computeSweepStats({
      ...COMPACT_V13_CONFIG,
      axes: {
        ...COMPACT_V13_CONFIG.axes,
        sanctuary_slot: ['luck'],
        luck: [],
      },
    });
    expect(luckOnly.validationErrors).toEqual([]);
    expect(luckOnly.usesLuck).toBe(false);
    expect(luckOnly.usesSanctuaryMode).toBe(true);
    expect(luckOnly.usesPhilosophy).toBe(true);
    expect(luckOnly.defenseComboCount).toBe(4);

    const phOnly = computeSweepStats({
      ...COMPACT_V13_CONFIG,
      axes: {
        ...COMPACT_V13_CONFIG.axes,
        sanctuary_slot: ['philosophy'],
        philosophy_mode: [],
      },
    });
    expect(phOnly.validationErrors).toEqual([]);
    expect(phOnly.usesPhilosophy).toBe(false);
    expect(phOnly.usesLuck).toBe(true);
    expect(phOnly.usesSanctuaryMode).toBe(true);
    expect(phOnly.defenseComboCount).toBe(6);
  });
});
