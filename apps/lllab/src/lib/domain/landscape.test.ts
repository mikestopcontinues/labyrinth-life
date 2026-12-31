import { describe, expect, it } from 'vitest';
import {
  aiMetricValue,
  bggRatingValue,
  buildDialLadder,
  buildLandscapeIndex,
  classifyConfidence,
  classifyEligibility,
  computeFrontierViewport,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  diffAxes,
  findEbPeaks,
  getOneEditNeighbors,
  hasFull5PlayerCounts,
  jointScoreValue,
  resolveDialLadderDisplayState,
} from './landscape';
import type { ConfigAxes, JointRecord } from './schemas';

function makeRecord(overrides: {
  key: string;
  board?: ConfigAxes['board'];
  hazard_move?: ConfigAxes['hazard_move'];
  sanctuary_slot?: ConfigAxes['sanctuary_slot'];
  command?: ConfigAxes['command'];
  eb246: number;
  raw?: number;
  avgN?: number;
  coalition: number;
  coherent?: boolean;
  okAll?: boolean;
  ded?: number;
}): JointRecord {
  const board = overrides.board ?? 'open';
  const hazard_move = overrides.hazard_move ?? 'stop';
  const sanctuary_slot = overrides.sanctuary_slot ?? 'know-how';
  const command = overrides.command ?? 'canon5';
  return {
    key: overrides.key,
    id: overrides.key,
    label: `${board} · ${hazard_move} · ${sanctuary_slot} · ${command}`,
    tags: [],
    coherent: overrides.coherent ?? true,
    okAll: overrides.okAll ?? true,
    axes: {
      board,
      hazard_move,
      fresh_hex: 'off',
      goal_swap: 'draw2-pick1',
      sanctuary_slot,
      sanctuary_mode: sanctuary_slot === 'none' ? 'none' : 'self-and-perim',
      luck: sanctuary_slot === 'luck' ? 'sanctuary' : 'replace-hand',
      philosophy_mode: sanctuary_slot === 'philosophy' ? 'sanctuary' : 'discard-blind-top',
      command,
      stealth_mode: 'white-only',
      charm_mode: 'flip-only',
      chapters_mode: 'off',
      side_hustle_mode: 'off',
      greed_reinvention: 'on',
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
    makeRecord({ key: 'pm18', board: 'pm18', eb246: 81.2, coalition: 7.79 }),
    makeRecord({ key: 'hijack', command: 'hijack3', eb246: 80.1, coalition: 7.83 }),
    makeRecord({
      key: 'incoh',
      command: 'hijack3',
      sanctuary_slot: 'luck',
      eb246: 79.0,
      coalition: 7.85,
      coherent: false,
    }),
  ];

  it('finds exact observed 1-edit neighbors and skips multi-axis jumps', () => {
    const idx = buildLandscapeIndex(sample);
    const edges = getOneEditNeighbors(idx, sample[0]!);
    expect(edges.map((e) => e.target.key).toSorted()).toEqual(['hijack', 'pm18', 'rico']);
    const rico = edges.find((e) => e.target.key === 'rico')!;
    expect(rico.axis).toBe('hazard_move');
    expect(rico.dEb5).toBeCloseTo(0.8);
    expect(rico.dCqrBgg).toBeCloseTo(-0.03);
  });

  it('builds a Dial Ladder highlighting the best passing 1-edit per axis', () => {
    const idx = buildLandscapeIndex(sample);
    const ladder = buildDialLadder(idx, sample[0]!, 'eb5');
    const moveRow = ladder.find((r) => r.axis === 'hazard_move')!;
    expect(moveRow.bestEdge?.target.key).toBe('rico');
    const boardRow = ladder.find((r) => r.axis === 'board')!;
    expect(boardRow.bestEdge?.dEb5).toBeCloseTo(-0.8);
    expect(boardRow.values.find((v) => v.value === 'pm18')?.observed).toBe(true);
  });

  it('computes the non-dominated Pareto step frontier ordered by 2–6P AI playability', () => {
    const eligible = sample.filter((r) => !classifyEligibility(r, DEFAULT_ELIGIBILITY).excluded);
    const frontier = computeParetoFrontier(eligible);
    expect(frontier.map((r) => r.key)).toEqual(['hijack', 'pm18', 'base', 'rico']);
  });

  it('zooms the scatter viewport tightly around the Pareto frontier while ignoring distant outliers', () => {
    const outlier = makeRecord({ key: 'outlier', eb246: 52.0, coalition: 6.1 });
    const f1 = makeRecord({ key: 'f1', eb246: 83.2, coalition: 7.56 });
    const f2 = makeRecord({ key: 'f2', eb246: 87.4, coalition: 7.42 });
    const vp = computeFrontierViewport({
      frontier: [f1, f2],
      fallbackRecords: [outlier, f1, f2],
      selected: f1,
      baseline: null,
    });
    expect(vp.xLo).toBeGreaterThanOrEqual(79);
    expect(vp.xLo).toBeLessThan(83.2);
    expect(vp.xHi).toBeGreaterThan(87.4);
    expect(vp.xHi).toBeLessThanOrEqual(90);
    expect(vp.yLo).toBeGreaterThanOrEqual(7.25);
    expect(vp.yLo).toBeLessThan(7.42);
    expect(vp.yHi).toBeGreaterThan(7.56);
    expect(vp.yHi).toBeLessThanOrEqual(7.7);
  });

  it('flags incoherent configs explicitly', () => {
    expect(classifyEligibility(sample[4]!, DEFAULT_ELIGIBILITY).excluded).toBe(true);
    const res = classifyEligibility(sample[3]!, DEFAULT_ELIGIBILITY);
    expect(res.excluded).toBe(false);
  });

  it('detects local EB246 peaks and diffs changed axes', () => {
    const rich = [
      ...sample,
      makeRecord({
        key: 'rico-pm18',
        board: 'pm18',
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
      { axis: 'hazard_move', label: 'Hazard Movement', baseVal: 'stop', candVal: 'ricochet' },
    ]);
  });

  it('distinguishes custom -to- target ladders from numeric target_offset=0 as 1-edit neighbors', () => {
    const t0 = makeRecord({
      key: 'open|stop|off|draw2-pick1|know-how|self-and-perim|replace-hand|discard-blind-top|canon5|white-only|flip-only|off|off|on|0',
      eb246: 80.5,
      coalition: 7.72,
    });
    const t191714 = makeRecord({
      key: 'open|stop|off|draw2-pick1|know-how|self-and-perim|replace-hand|discard-blind-top|canon5|white-only|flip-only|off|off|on|0-to-2p19-4p17-6p14',
      eb246: 81.2,
      coalition: 7.75,
    });
    const t191715 = makeRecord({
      key: 'open|stop|off|draw2-pick1|know-how|self-and-perim|replace-hand|discard-blind-top|canon5|white-only|flip-only|off|off|on|0-to-2p19-4p17-6p15',
      eb246: 82.3,
      coalition: 7.78,
    });
    const idx = buildLandscapeIndex([t0, t191714, t191715]);
    expect(idx.axisDomain.get('target_offset')).toEqual(['0', '2p19-4p17-6p14', '2p19-4p17-6p15']);
    const edges = getOneEditNeighbors(idx, t0);
    expect(edges.map((e) => e.toValue)).toEqual(['2p19-4p17-6p14', '2p19-4p17-6p15']);
    const diffs = diffAxes(t0, t191715);
    expect(diffs).toEqual([
      { axis: 'target_offset', label: 'Point targets', baseVal: '0', candVal: '2p19-4p17-6p15' },
    ]);
  });

  it('uses eb5 and jointScore5p when all 5 player counts exist while falling back cleanly on 3-count configs', () => {
    const c3 = makeRecord({ key: 'c3', eb246: 84.0, coalition: 7.78 });
    const c5Base = makeRecord({ key: 'c5', eb246: 83.5, coalition: 7.8 });
    const c5: JointRecord = {
      ...c5Base,
      ai: { ...c5Base.ai, eb5: 86.28 },
      audience: { ...c5Base.audience, cqrBgg: 7.42, probBgg750: 0.44 },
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
    expect(aiMetricValue(c3)).toBe(84.0);
    expect(aiMetricValue(c5)).toBe(86.28);
    expect(jointScoreValue(c5)).toBe(90.71);
    expect(jointScoreValue(c3)).toBe(c3.jointScore);
    expect(bggRatingValue(c5)).toBeCloseTo(7.42);
    const fRating = computeParetoFrontier([c3, c5]);
    expect(fRating.map((r) => r.key)).toEqual(['c3', 'c5']);
  });

  it('retains all canonical axis options and classifies confidence tiers cleanly', () => {
    const openRec = makeRecord({
      key: 'open-only',
      board: 'open',
      eb246: 81.0,
      coalition: 7.75,
      avgN: 60,
    });
    const estPm18: JointRecord = {
      ...makeRecord({ key: 'pm18-est', board: 'pm18', eb246: 89.0, coalition: 7.78, avgN: 0 }),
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
    const lowRico = makeRecord({
      key: 'rico-low',
      hazard_move: 'ricochet',
      eb246: 82.0,
      coalition: 7.76,
      avgN: 12,
    });

    const idx = buildLandscapeIndex([openRec, estPm18, lowRico]);
    expect(idx.axisDomain.get('board')).toEqual(['open', 'pm18']);
    expect(idx.axisDomain.get('hazard_move')).toEqual(['stop', 'ricochet']);

    expect(classifyConfidence(null)).toBe('untested');
    expect(classifyConfidence(estPm18)).toBe('estimated');
    expect(classifyConfidence(lowRico)).toBe('low');
    expect(classifyConfidence(openRec)).toBe('confident');

    const ladder = buildDialLadder(idx, openRec, 'eb5');
    const boardRow = ladder.find((r) => r.axis === 'board')!;
    expect(boardRow.values.map((v) => [v.value, v.confidence])).toEqual([
      ['open', 'confident'],
      ['pm18', 'estimated'],
    ]);
    expect(boardRow.bestEdge?.toValue).toBe('pm18');
  });

  it('resolveDialLadderDisplayState holds rows while pending for same metric, responds to metric changes, and updates on settle', () => {
    const recA = makeRecord({ key: 'cfg-a', board: 'open', eb246: 80.0, coalition: 7.7 });
    const recB = makeRecord({ key: 'cfg-b', board: 'pm18', eb246: 83.5, coalition: 7.82 });
    const idx = buildLandscapeIndex([recA, recB]);
    const rowsA_eb5 = buildDialLadder(idx, recA, 'eb5');
    const rowsB_eb5 = buildDialLadder(idx, recB, 'eb5');
    const rowsB_bgg = buildDialLadder(idx, recB, 'cqrBgg');

    // Initial mount adopts incoming rows even when pending
    const init = resolveDialLadderDisplayState(undefined, rowsA_eb5, 'eb5', true);
    expect(init).toEqual({ metric: 'eb5', rows: rowsA_eb5 });

    // Empty previous state never freezes empty while pending
    const fromEmpty = resolveDialLadderDisplayState(
      { metric: 'eb5', rows: [] },
      rowsA_eb5,
      'eb5',
      true,
    );
    expect(fromEmpty).toEqual({ metric: 'eb5', rows: rowsA_eb5 });

    // Pending with unchanged metric retains previous rows by reference (prevents layout collapse)
    const held = resolveDialLadderDisplayState(init, rowsB_eb5, 'eb5', true);
    expect(held).toBe(init);
    expect(held.rows).toBe(rowsA_eb5);

    // Changing deltaMetric while still pending MUST NOT be ignored
    const switchedMetric = resolveDialLadderDisplayState(held, rowsB_bgg, 'cqrBgg', true);
    expect(switchedMetric).not.toBe(held);
    expect(switchedMetric).toEqual({ metric: 'cqrBgg', rows: rowsB_bgg });

    // Settling pending to false ALWAYS displays true rows for the current config (even empty)
    const settled = resolveDialLadderDisplayState(held, rowsB_eb5, 'eb5', false);
    expect(settled).toEqual({ metric: 'eb5', rows: rowsB_eb5 });
    const settledEmpty = resolveDialLadderDisplayState(settled, [], 'eb5', false);
    expect(settledEmpty).toEqual({ metric: 'eb5', rows: [] });
  });
});
