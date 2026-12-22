import { describe, expect, it } from 'vitest';
import {
  aiMetricValue,
  buildDialLadder,
  buildLandscapeIndex,
  classifyConfidence,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  diffAxes,
  findEbPeaks,
  getOneEditNeighbors,
  hasFull5PlayerCounts,
  jointScoreForMode,
} from './landscape';
import type { JointRecord } from './schemas';

function makeRecord(overrides: {
  key: string;
  board?: string;
  hazards?: string;
  void_rule?: string;
  hazard_move?: string;
  eb246: number;
  raw?: number;
  avgN?: number;
  coalition: number;
  coherent?: boolean;
  okAll?: boolean;
  ded?: number;
}): JointRecord {
  const board = overrides.board ?? 'open';
  const hazards = overrides.hazards ?? 'physical-only';
  const void_rule = overrides.void_rule ?? 'auto-replace';
  const hazard_move = overrides.hazard_move ?? 'stop';
  return {
    key: overrides.key,
    id: overrides.key,
    label: `${board} · ${hazards} · ${void_rule} · ${hazard_move}`,
    tags: [],
    coherent: overrides.coherent ?? true,
    okAll: overrides.okAll ?? true,
    axes: {
      board,
      turn_order: 'choice',
      hazards,
      void_rule,
      hazard_move,
      luck: 'replace-hand',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      command: 'target5',
      rules_weight: 4,
    },
    ai: {
      raw: overrides.raw ?? overrides.eb246 + 1.5,
      raw246: overrides.raw ?? overrides.eb246 + 1.5,
      eb246: overrides.eb246,
      avgN: overrides.avgN ?? 180,
      skill: 75,
      pacing: 90,
      arc: 80,
      fairness: 92,
      turns: 33,
      p95: 58,
      sdPct: 0,
      lossPct: 12,
      ded: overrides.ded ?? 0,
      vl: 0.5,
    },
    audience: {
      coalition: overrides.coalition,
      bggNorm100: 95,
      coreBgg: 8.0,
      addrBgg: 7.7,
      buyerBgg: 7.6,
      churnPct: 1.0,
      strategy24p: 7.3,
      social46p: 7.3,
      lossAversion: 0.08,
      teachMin: 5.4,
      weight: 2.1,
      playTimeMin: 24,
      sweetMaxP: 5,
      bestAt: 'Best: 3P/4P',
      paretoAudience: false,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    jointScore: (overrides.eb246 + 95) / 2,
    cells: [],
    jointParetoStd: false,
  };
}

describe('landscape domain analytics', () => {
  const sample = [
    makeRecord({ key: 'base', eb246: 82.0, coalition: 7.75 }),
    makeRecord({ key: 'rico', hazard_move: 'ricochet', eb246: 82.8, coalition: 7.72 }),
    makeRecord({ key: 'pm9', board: 'pm9', eb246: 81.2, coalition: 7.79 }),
    makeRecord({ key: 'zero', hazards: 'zero-stakes', eb246: 80.1, coalition: 7.83 }),
    makeRecord({
      key: 'incoh',
      hazards: 'zero-stakes',
      void_rule: 'optional-swap',
      eb246: 79.0,
      coalition: 7.85,
      coherent: false,
    }),
  ];

  it('finds exact observed 1-edit neighbors and skips multi-axis jumps', () => {
    const idx = buildLandscapeIndex(sample);
    const edges = getOneEditNeighbors(idx, sample[0]!);
    expect(edges.map((e) => e.target.key).toSorted()).toEqual(['pm9', 'rico', 'zero']);
    const rico = edges.find((e) => e.target.key === 'rico')!;
    expect(rico.axis).toBe('hazard_move');
    expect(rico.dEb).toBeCloseTo(0.8);
    expect(rico.dBgg).toBeCloseTo(-0.03);
  });

  it('builds a Dial Ladder highlighting the best passing 1-edit per axis', () => {
    const idx = buildLandscapeIndex(sample);
    const ladder = buildDialLadder(idx, sample[0]!, 'eb246');
    const moveRow = ladder.find((r) => r.axis === 'hazard_move')!;
    expect(moveRow.bestEdge?.target.key).toBe('rico');
    const boardRow = ladder.find((r) => r.axis === 'board')!;
    expect(boardRow.bestEdge?.dEb).toBeCloseTo(-0.8);
    expect(boardRow.values.find((v) => v.value === 'pm9')?.observed).toBe(true);
  });

  it('computes the non-dominated Pareto step frontier ordered by EB246', () => {
    const eligible = sample.filter((r) => !classifyEligibility(r, DEFAULT_ELIGIBILITY).excluded);
    const frontier = computeParetoFrontier(eligible);
    expect(frontier.map((r) => r.key)).toEqual(['zero', 'pm9', 'base', 'rico']);
  });

  it('flags incoherent and zero-tension configs explicitly', () => {
    expect(classifyEligibility(sample[4]!, DEFAULT_ELIGIBILITY).excluded).toBe(true);
    const withTension = { ...DEFAULT_ELIGIBILITY, excludeZeroTension: true };
    const res = classifyEligibility(sample[3]!, withTension);
    expect(res.excluded).toBe(true);
    expect(res.reasons).toContain('no hazard stakes');
  });

  it('detects local EB246 peaks and diffs changed axes', () => {
    const rich = [
      ...sample,
      makeRecord({
        key: 'rico-pm9',
        board: 'pm9',
        hazard_move: 'ricochet',
        eb246: 81.5,
        coalition: 7.7,
      }),
    ];
    const idx = buildLandscapeIndex(rich);
    const peaks = findEbPeaks(rich, idx, 10);
    expect(peaks.map((p) => p.record.key)).toEqual(['rico']);
    expect(peaks[0]?.isGlobal).toBe(true);
    const diffs = diffAxes(sample[0]!, sample[1]!);
    expect(diffs).toEqual([
      { axis: 'hazard_move', label: 'Hazard movement', baseVal: 'stop', candVal: 'ricochet' },
    ]);
  });

  it('distinguishes custom -to- target ladders from numeric target_offset=0 as 1-edit neighbors', () => {
    const t0 = makeRecord({
      key: 'open|choice|physical-only|optional-swap|stop|replace-hand|know-how|self-and-perim|target5|||0',
      eb246: 80.5,
      coalition: 7.72,
    });
    const t191714 = makeRecord({
      key: 'open|choice|physical-only|optional-swap|stop|replace-hand|know-how|self-and-perim|target5|||0-to-2p19-4p17-6p14',
      eb246: 81.2,
      coalition: 7.75,
    });
    const t191715 = makeRecord({
      key: 'open|choice|physical-only|optional-swap|stop|replace-hand|know-how|self-and-perim|target5|||0-to-2p19-4p17-6p15',
      eb246: 82.3,
      coalition: 7.78,
    });
    const idx = buildLandscapeIndex([t0, t191714, t191715]);
    expect(idx.axisDomain.get('target_offset')).toEqual(['0', '2p19-4p17-6p14', '2p19-4p17-6p15']);
    const edges = getOneEditNeighbors(idx, t0);
    expect(edges.map((e) => e.toValue)).toEqual(['2p19-4p17-6p14', '2p19-4p17-6p15']);
    const diffs = diffAxes(t0, t191715);
    expect(diffs).toEqual([
      { axis: 'target_offset', label: 'Target score', baseVal: '0', candVal: '2p19-4p17-6p15' },
    ]);
  });

  it('surfaces eb5 and jointScore5p when all 5 player counts exist while falling back cleanly on 3-count configs', () => {
    const c3 = makeRecord({ key: 'c3', eb246: 84.0, coalition: 7.78 });
    const c5: JointRecord = {
      ...makeRecord({ key: 'c5', eb246: 83.5, coalition: 7.8 }),
      ai: { ...makeRecord({ key: 'c5', eb246: 83.5, coalition: 7.8 }).ai, eb5: 86.28 },
      jointScore5p: 90.71,
      cells: [2, 3, 4, 5, 6].map((p) => ({
        p,
        t: 18,
        n: 180,
        pm: 87,
        sk: 80,
        pc: 90,
        ar: 85,
        fr: 92,
        tr: 32,
        p95: 50,
        sd: 0,
        ls: 10,
        vl: 0.2,
        de: 0,
        ok: true,
      })),
    };
    expect(hasFull5PlayerCounts(c3)).toBe(false);
    expect(hasFull5PlayerCounts(c5)).toBe(true);
    expect(hasFull5PlayerCounts({ ...c5, cells: [], cellCount: 5 })).toBe(true);
    expect(hasFull5PlayerCounts({ ...c5, cells: [], cellCount: 3 })).toBe(false);
    expect(aiMetricValue(c3, 'eb5')).toBe(84.0);
    expect(aiMetricValue(c5, 'eb5')).toBe(86.28);
    expect(jointScoreForMode(c5, 'eb5')).toBe(90.71);
    expect(jointScoreForMode(c5, 'eb246')).toBe(c5.jointScore);
    const f246 = computeParetoFrontier([c3, c5], 'coalition', 'eb246');
    const f5 = computeParetoFrontier([c3, c5], 'coalition', 'eb5');
    expect(f246.map((r) => r.key)).toEqual(['c5', 'c3']);
    expect(f5.map((r) => r.key)).toEqual(['c5']);
  });

  it('retains all canonical axis options and classifies confidence tiers cleanly', () => {
    const openRec = makeRecord({
      key: 'open-only',
      board: 'open',
      eb246: 81.0,
      coalition: 7.75,
      avgN: 60,
    });
    const estPm9: JointRecord = {
      ...makeRecord({ key: 'pm9-est', board: 'pm9', eb246: 89.0, coalition: 7.78, avgN: 0 }),
      bayes: {
        source: 'surrogate',
        joint5Mean: 89,
        joint5Sd: 1.5,
        joint5Ci90: [86.5, 91.5],
        joint5Ci95: [86, 92],
        bggCi90: [7.6, 7.9],
        pGatePass: 0.9,
        pPareto: 0.2,
        pTopK: 0.1,
        acquisitionScore: 1,
        acquisitionBucket: 'coverage',
        minCellN: 0,
        maxCellN: 0,
        totalGames: 0,
      },
    };
    const lowPm18 = makeRecord({
      key: 'pm18-low',
      board: 'pm18',
      eb246: 82.0,
      coalition: 7.76,
      avgN: 12,
    });

    const idx = buildLandscapeIndex([openRec, estPm9, lowPm18]);
    expect(idx.axisDomain.get('board')).toEqual(['open', 'pm18', 'pm9', 'pm0']);
    expect(idx.axisDomain.get('turn_order')).toEqual(['choice', 'move-first', 'play-move-power']);

    expect(classifyConfidence(null)).toBe('untested');
    expect(classifyConfidence(estPm9)).toBe('estimated');
    expect(classifyConfidence(lowPm18)).toBe('low');
    expect(classifyConfidence(openRec)).toBe('confident');

    const ladder = buildDialLadder(idx, openRec, 'eb246');
    const boardRow = ladder.find((r) => r.axis === 'board')!;
    expect(boardRow.values.map((v) => [v.value, v.confidence])).toEqual([
      ['open', 'confident'],
      ['pm18', 'low'],
      ['pm9', 'estimated'],
      ['pm0', 'untested'],
    ]);
    expect(boardRow.bestEdge?.toValue).toBe('pm18');
  });
});
