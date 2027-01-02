import { describe, expect, it } from 'vitest';
import {
  aiMetricValue,
  approxScoreSe,
  bggRatingValue,
  classifyConfidence,
  classifyEligibility,
  computeFrontierViewport,
  computeNumericFrontierViewport,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  formatSigned,
  hasFull5PlayerCounts,
  jointScoreValue,
  matchesActiveSweepConfig,
  maxTestedGames,
  metricValue,
} from './landscapeMetrics';
import type { ConfigAxes, JointRecord } from './schemas';
import { DEFAULT_SWEEP_CONFIG } from './sweepSchemas';

function makeRec(overrides: {
  readonly key: string;
  readonly board?: ConfigAxes['board'];
  readonly hazard_move?: ConfigAxes['hazard_move'];
  readonly eb246?: number;
  readonly eb5?: number;
  readonly avgN?: number;
  readonly coalition?: number;
  readonly cqrBgg?: number;
  readonly jointScore?: number;
  readonly jointScore5p?: number;
  readonly lossPct?: number;
  readonly teachMin?: number;
  readonly ded?: number;
  readonly coherent?: boolean;
  readonly okAll?: boolean;
  readonly cellCount?: number;
  readonly bayes?: JointRecord['bayes'];
}): JointRecord {
  const eb246 = overrides.eb246 ?? 84;
  return {
    key: overrides.key,
    id: overrides.key,
    label: overrides.key,
    tags: [],
    coherent: overrides.coherent ?? true,
    okAll: overrides.okAll ?? true,
    axes: {
      board: overrides.board ?? 'open',
      hazard_move: overrides.hazard_move ?? 'stop',
      fresh_hex: 'off',
      goal_swap: 'draw2-pick1',
      sanctuary_slot: 'philosophy',
      sanctuary_mode: 'card-only',
      luck: 'draw3-keep3',
      philosophy_mode: 'sanctuary',
      command: 'canon5',
      stealth_mode: 'white-only',
      charm_mode: 'flip-only',
      chapters_mode: 'off',
      side_hustle_mode: 'off',
      greed_reinvention: 'on',
      rules_weight: 5,
    },
    ai: {
      raw: eb246 + 0.5,
      raw246: eb246 + 0.5,
      eb246,
      ...(overrides.eb5 !== undefined ? { eb5: overrides.eb5 } : {}),
      avgN: overrides.avgN ?? 36,
      skill: 80,
      pacing: 90,
      arc: 85,
      fairness: 88,
      turns: 36,
      p95: 50,
      sdPct: 0.5,
      lossPct: overrides.lossPct ?? 9.5,
      ded: overrides.ded ?? 0.05,
      vl: 0.2,
    },
    audience: {
      coalition: overrides.coalition ?? 7.7,
      ...(overrides.cqrBgg !== undefined ? { cqrBgg: overrides.cqrBgg } : {}),
      bggNorm100: 94,
      coreBgg: 7.9,
      addrBgg: 7.6,
      buyerBgg: 7.5,
      churnPct: 1.2,
      strategy24p: 7.4,
      social46p: 7.3,
      lossAversion: 0.05,
      teachMin: overrides.teachMin ?? 5.5,
      weight: 2.1,
      playTimeMin: 32,
      sweetMaxP: 5,
      bestAt: 'Best: 3P/4P',
      paretoAudience: true,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    jointScore: overrides.jointScore ?? 88.5,
    ...(overrides.jointScore5p !== undefined ? { jointScore5p: overrides.jointScore5p } : {}),
    cells: [],
    ...(overrides.cellCount !== undefined ? { cellCount: overrides.cellCount } : {}),
    jointParetoStd: false,
    ...(overrides.bayes !== undefined ? { bayes: overrides.bayes } : {}),
  };
}

describe('landscapeMetrics domain helpers', () => {
  it('classifies confidence across null, surrogate, zero-sample, low-avgN, low-minCellN, and confident records', () => {
    expect(classifyConfidence(null)).toBe('untested');
    expect(classifyConfidence(makeRec({ key: 'zero-n', avgN: 0 }))).toBe('estimated');
    expect(
      classifyConfidence(
        makeRec({
          key: 'surrogate',
          avgN: 24,
          bayes: {
            source: 'surrogate',
            joint5Mean: 88,
            joint5Sd: 1,
            joint5Ci90: [86, 90],
            joint5Ci95: [85, 91],
            bggCi90: [7.5, 7.8],
            pGatePass: 0.9,
            pPareto: 0.5,
            pTopK: 0.4,
            acquisitionScore: 0.5,
            acquisitionBucket: 'coverage',
            minCellN: 24,
            maxCellN: 24,
            totalGames: 96,
          },
        }),
      ),
    ).toBe('estimated');
    expect(classifyConfidence(makeRec({ key: 'low-avg', avgN: 17 }))).toBe('low');
    expect(
      classifyConfidence(
        makeRec({
          key: 'low-min-cell',
          avgN: 24,
          bayes: {
            source: 'measured',
            joint5Mean: 88,
            joint5Sd: 1,
            joint5Ci90: [86, 90],
            joint5Ci95: [85, 91],
            bggCi90: [7.5, 7.8],
            pGatePass: 0.9,
            pPareto: 0.5,
            pTopK: 0.4,
            acquisitionScore: 0.5,
            acquisitionBucket: 'lucb',
            minCellN: 8,
            maxCellN: 40,
            totalGames: 96,
          },
        }),
      ),
    ).toBe('low');
    expect(
      classifyConfidence(
        makeRec({
          key: 'conf-bayes',
          avgN: 24,
          bayes: {
            source: 'measured',
            joint5Mean: 88,
            joint5Sd: 1,
            joint5Ci90: [86, 90],
            joint5Ci95: [85, 91],
            bggCi90: [7.5, 7.8],
            pGatePass: 0.9,
            pPareto: 0.5,
            pTopK: 0.4,
            acquisitionScore: 0.5,
            acquisitionBucket: 'settled',
            minCellN: 12,
            maxCellN: 36,
            totalGames: 96,
          },
        }),
      ),
    ).toBe('confident');
    expect(classifyConfidence(makeRec({ key: 'conf-plain', avgN: 18 }))).toBe('confident');
  });

  it('evaluates all 5 metricValue keys, fallback accessors, approxScoreSe, and formatSigned', () => {
    const rec = makeRec({
      key: 'm1',
      eb246: 82,
      eb5: 85.4,
      coalition: 7.72,
      cqrBgg: 7.64,
      jointScore: 87.1,
      jointScore5p: 89.2,
      lossPct: 11.4,
      teachMin: 6.2,
      cellCount: 4,
    });
    expect(hasFull5PlayerCounts(rec)).toBe(true);
    expect(aiMetricValue(rec)).toBe(85.4);
    expect(bggRatingValue(rec)).toBe(7.64);
    expect(jointScoreValue(rec)).toBe(89.2);

    expect(metricValue(rec, 'eb5')).toBe(85.4);
    expect(metricValue(rec, 'cqrBgg')).toBe(7.64);
    expect(metricValue(rec, 'lossPct')).toBe(11.4);
    expect(metricValue(rec, 'teachMin')).toBe(6.2);
    expect(metricValue(rec, 'jointScore')).toBe(89.2);

    expect(approxScoreSe(0)).toBe(8);
    expect(approxScoreSe(2)).toBe(8);
    expect(approxScoreSe(16)).toBe(4);
    expect(approxScoreSe(64)).toBe(2);

    expect(formatSigned(1.234)).toBe('+1.23');
    expect(formatSigned(-1.234)).toBe('−1.23');
    expect(formatSigned(0.001)).toBe('0.00');
    expect(formatSigned(-0.001)).toBe('0.00');
    expect(formatSigned(0.001, 3)).toBe('+0.001');
    expect(formatSigned(0.0001, 3)).toBe('0.000');
  });

  it('evaluates every classifyEligibility predicate individually and in combination', () => {
    const rec = makeRec({
      key: 'elig',
      board: 'pm18',
      hazard_move: 'ricochet',
      coherent: false,
      okAll: false,
      ded: 0.75,
      avgN: 10,
    });

    const allFail = classifyEligibility(rec, {
      requireCoherent: true,
      requireGatePass: true,
      maxDeadEndDodge: 0.25,
      boardFilter: 'open',
      hazardMoveFilter: 'stop',
      minAvgN: 20,
    });
    expect(allFail.excluded).toBe(true);
    expect(allFail.reasons).toHaveLength(6);
    expect(allFail.reasons[0]).toContain('invalid defense slot combo');
    expect(allFail.reasons[1]).toContain('failed playability check');
    expect(allFail.reasons[2]).toContain('Dead-end dodges');
    expect(allFail.reasons[3]).toContain('board ≠ open');
    expect(allFail.reasons[4]).toContain('hazard move ≠ stop');
    expect(allFail.reasons[5]).toContain('10 games < 20 min');

    const allPass = classifyEligibility(rec, {
      requireCoherent: false,
      requireGatePass: false,
      maxDeadEndDodge: 0.75,
      boardFilter: 'pm18',
      hazardMoveFilter: 'ricochet',
      minAvgN: 10,
    });
    expect(allPass).toEqual({ excluded: false, reasons: [] });

    expect(classifyEligibility(makeRec({ key: 'ok' }), DEFAULT_ELIGIBILITY)).toEqual({
      excluded: false,
      reasons: [],
    });
  });

  it('computes Pareto frontier with AI tie-breakers, dominated points, and empty input', () => {
    expect(computeParetoFrontier([])).toEqual([]);
    const a = makeRec({ key: 'a', eb246: 86, coalition: 7.6 });
    const aTieBetter = makeRec({ key: 'a-better', eb246: 86, coalition: 7.75 });
    const dominated = makeRec({ key: 'dom', eb246: 84, coalition: 7.7 });
    const highBgg = makeRec({ key: 'high-bgg', eb246: 82, coalition: 7.85 });

    const frontier = computeParetoFrontier([a, dominated, highBgg, aTieBetter]);
    expect(frontier.map((r) => r.key)).toEqual(['high-bgg', 'a-better']);
  });

  it('computes scatter viewports for empty sets, fallback records, near-frontier expansion on all 4 sides, and wide spans', () => {
    expect(computeFrontierViewport({ frontier: [], fallbackRecords: [] })).toEqual({
      xLo: 70,
      xHi: 90,
      xStep: 5,
      yLo: 7.0,
      yHi: 7.8,
      yStep: 0.2,
    });

    // Fallback records when frontier is empty
    const fb1 = makeRec({ key: 'fb1', eb246: 80, coalition: 7.4 });
    const fb2 = makeRec({ key: 'fb2', eb246: 84, coalition: 7.6 });
    const vpFallback = computeFrontierViewport({
      frontier: [],
      fallbackRecords: [fb1, fb2],
      selected: makeRec({ key: 'sel-low', eb246: 77.5, coalition: 7.25 }),
      baseline: makeRec({ key: 'base-high', eb246: 85.5, coalition: 7.72 }),
    });
    expect(vpFallback.xLo).toBeLessThanOrEqual(77.5);
    expect(vpFallback.xHi).toBeGreaterThanOrEqual(85.5);
    expect(vpFallback.yLo).toBeLessThanOrEqual(7.25);
    expect(vpFallback.yHi).toBeGreaterThanOrEqual(7.72);

    // Wide span auto-scales nice steps by powers of 10 so arbitrary-unit scatters never explode ticks
    const wideLo = makeRec({ key: 'wide-lo', eb246: 5, coalition: 3.1 });
    const wideHi = makeRec({ key: 'wide-hi', eb246: 99, coalition: 9.2 });
    const vpWide = computeFrontierViewport({
      frontier: [wideLo, wideHi],
      fallbackRecords: [wideLo, wideHi],
    });
    expect((vpWide.xHi - vpWide.xLo) / vpWide.xStep).toBeLessThanOrEqual(10);
    expect((vpWide.yHi - vpWide.yLo) / vpWide.yStep).toBeLessThanOrEqual(9);

    // Non-finite anchors must fall back cleanly to valid finite fallbackPoints
    const vpBadAnchors = computeNumericFrontierViewport({
      anchors: [{ x: Number.NaN, y: Number.POSITIVE_INFINITY }],
      fallbackPoints: [
        { x: 10, y: 20 },
        { x: 90, y: 100 },
      ],
    });
    expect(vpBadAnchors.xLo).toBeLessThanOrEqual(10);
    expect(vpBadAnchors.xHi).toBeGreaterThanOrEqual(90);
    expect((vpBadAnchors.yHi - vpBadAnchors.yLo) / vpBadAnchors.yStep).toBeLessThanOrEqual(9);
  });

  it('matchesActiveSweepConfig respects conditional sanctuary slots, optional defaults, and classifies activeSweepOnly', () => {
    const sweep = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        board: ['open'] as ('open' | 'pm18')[],
        sanctuary_slot: ['luck'] as ('none' | 'know-how' | 'luck' | 'philosophy')[],
        luck: ['replace-hand'] as ('draw3-keep3' | 'draw2-keep3' | 'replace-hand')[],
        command: ['hijack3'] as ('canon5' | 'canon3' | 'hijack3')[],
      },
    };
    const rec = makeRec({ key: 'active-1', board: 'open', avgN: 48 });
    rec.axes.sanctuary_slot = 'luck';
    rec.axes.luck = 'draw3-keep3'; // inactive because sanctuary replaces luck
    rec.axes.command = 'hijack3';
    rec.axes.philosophy_mode = 'discard-blind-top';
    expect(matchesActiveSweepConfig(rec, sweep)).toBe(true);
    expect(matchesActiveSweepConfig(rec, null)).toBe(false);

    expect(
      classifyEligibility(rec, { ...DEFAULT_ELIGIBILITY, activeSweepOnly: false }, sweep).excluded,
    ).toBe(false);
    expect(
      classifyEligibility(rec, { ...DEFAULT_ELIGIBILITY, activeSweepOnly: true }, sweep).excluded,
    ).toBe(false);

    const outRec = makeRec({ key: 'hist-1', board: 'pm18', avgN: 120 });
    outRec.axes.sanctuary_slot = 'luck';
    outRec.axes.command = 'hijack3';
    outRec.axes.philosophy_mode = 'discard-blind-top';
    expect(matchesActiveSweepConfig(outRec, sweep)).toBe(false);
    const excl = classifyEligibility(
      outRec,
      { ...DEFAULT_ELIGIBILITY, activeSweepOnly: true },
      sweep,
    );
    expect(excl.excluded).toBe(true);
    expect(excl.reasons).toContain('outside active sweep');

    expect(maxTestedGames([])).toBe(0);
    expect(maxTestedGames([rec, outRec])).toBe(120);

    // Empty sanctuary_mode / luck arrays in sweep align with rules defaults (self-or-perim / draw3-keep3).
    const emptyDefenseSweep = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        board: ['open'] as ('open' | 'pm18')[],
        sanctuary_slot: ['know-how'] as ('none' | 'know-how' | 'luck' | 'philosophy')[],
        sanctuary_mode: [],
        luck: [],
      },
    };
    const defRec = makeRec({ key: 'def-sanc', board: 'open', avgN: 24 });
    defRec.axes.sanctuary_slot = 'know-how';
    defRec.axes.sanctuary_mode = 'self-or-perim';
    defRec.axes.luck = 'draw3-keep3';
    defRec.axes.philosophy_mode = 'discard-blind-top';
    expect(matchesActiveSweepConfig(defRec, emptyDefenseSweep)).toBe(true);
    defRec.axes.sanctuary_mode = 'card-only';
    expect(matchesActiveSweepConfig(defRec, emptyDefenseSweep)).toBe(false);
  });
});
