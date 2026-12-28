import { describe, expect, it } from 'vitest';
import type { JointConfigDetail, JointRecord, TargetCurvePoint } from './schemas';
import {
  applyTargetOverrides,
  canonicalizeAxesForPriorityQueue,
  formatTargetShift,
  formatTargetVector,
  getRecordTargetOpt,
  hasActiveTargetAtBound,
  isDecoupledTargetRecord,
  monotonicDirectionLabel,
  parseTargetsParam,
  semanticPriorityCellKey,
  serializeTargetsParam,
  stripTrailingTargetsFromLabel,
  targetsEqual,
} from './targetOverrides';

function makePoint(
  p: number,
  target: number,
  isOpt: boolean,
  pm: number,
  turns: number,
  bggDelta: number,
): TargetCurvePoint {
  return {
    players: p,
    target,
    n: isOpt ? 36 : 0,
    isOpt,
    pm,
    se: 1.0,
    ci90Lo: pm - 1.6,
    ci90Hi: pm + 1.6,
    turns,
    p95: Math.round(turns * 1.4),
    sdPct: 1.0,
    skill: 75,
    pacing: 90,
    arc: 80,
    fairness: 85,
    lossPct: 10,
    pOk: 0.95,
    bggDelta,
    jointP: Math.round((0.55 * pm + 0.45 * ((7.4 + bggDelta - 3) * 20)) * 100) / 100,
  };
}

describe('targetOverrides live recomputation & helpers', () => {
  it('parses and serializes shareable ?targets= URL params cleanly', () => {
    expect(parseTargetsParam('22,20,18,16')).toEqual({ 2: 22, 3: 20, 4: 18, 5: 16 });
    expect(parseTargetsParam('22,20,18,16,15')).toEqual({ 2: 22, 3: 20, 4: 18, 5: 16 });
    expect(parseTargetsParam('bad')).toEqual({});
    expect(parseTargetsParam('2,20,18,16')).toEqual({});
    expect(serializeTargetsParam({}, [24, 20, 18, 16, 16])).toBeUndefined();
    expect(serializeTargetsParam({ 2: 22 }, [24, 20, 18, 16, 16])).toBe('22,20,18,16');
  });

  it('formats target shifts, monotonic direction labels, and strips trailing target suffixes from labels', () => {
    const shift = formatTargetShift([24, 20, 18, 16, 16], [21, 20, 17, 16, 16]);
    expect(shift.changed).toBe(true);
    expect(shift.compactDelta).toBe('−3/0/−1/0');
    expect(monotonicDirectionLabel([24, 20, 18, 16, 16])).toBe('T₂ ≥ … ≥ T₅');
    expect(monotonicDirectionLabel([14, 16, 18, 20, 20])).toBe('T₂ ≤ … ≤ T₅');
    expect(monotonicDirectionLabel([18, 18, 18, 18, 18])).toBe('flat');
    expect(stripTrailingTargetsFromLabel('open · choice · physical-only · T* 24/20/18/16/15')).toBe(
      'open · choice · physical-only',
    );
    expect(stripTrailingTargetsFromLabel('Open · choice · physical-only · T*:26/20/17/17/17')).toBe(
      'Open · choice · physical-only',
    );
    expect(stripTrailingTargetsFromLabel('open · choice [2p24-3p20-4p18-5p16-6p15]')).toBe(
      'open · choice',
    );
  });

  it('recomputes record + dossier metrics live when overriding a player count target', () => {
    const rec: JointRecord = {
      key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|canon5|remove-only||opt',
      id: 'v9-1',
      label: 'open · choice · T* 24/20/18/16/15',
      tags: ['v9'],
      coherent: true,
      okAll: true,
      axes: {
        board: 'open',
        turn_order: 'choice',
        hazards: 'physical-only',
        void_rule: 'optional-swap',
        hazard_move: 'stop',
        luck: 'draw3-keep3',
        sanctuary_slot: 'deviance',
        sanctuary_mode: 'perim-inhab',
        command: 'canon5',
        rules_weight: 5,
        know_how_override: 'remove-only',
      },
      ai: {
        raw: 85,
        raw246: 85,
        eb246: 85,
        eb5: 85,
        avgN: 36,
        skill: 75,
        pacing: 90,
        arc: 80,
        fairness: 85,
        turns: 40,
        p95: 56,
        sdPct: 1,
        lossPct: 10,
        ded: 0,
        vl: 0.2,
      },
      audience: {
        coalition: 7.7,
        bggNorm100: 94,
        coreBgg: 7.9,
        addrBgg: 7.6,
        buyerBgg: 7.5,
        churnPct: 1.5,
        strategy24p: 7.4,
        social46p: 7.3,
        lossAversion: 0.05,
        teachMin: 6,
        weight: 2.1,
        playTimeMin: 30,
        sweetMaxP: 5,
        bestAt: 'Best: 3P/4P',
        paretoAudience: true,
        cqrBgg: 7.45,
        cqr80: [7.05, 7.85],
        cqr90: [6.88, 8.02],
        probBgg750: 0.45,
        probBgg785: 0.1,
        frictions: [],
        cohorts: [],
        poll: [],
      },
      jointScore: 89.05,
      jointScore5p: 89.05,
      cells: [],
      cellCount: 4,
      jointParetoStd: true,
    };

    const optVec = [24, 20, 18, 16] as const;
    const curves: TargetCurvePoint[] = [];
    for (let i = 0; i < 4; i++) {
      const p = i + 2;
      const tOpt = optVec[i]!;
      curves.push(makePoint(p, tOpt, true, 85, 40, 0.05));
      curves.push(makePoint(p, tOpt - 2, false, 80, 34, -0.05));
    }

    const detail: JointConfigDetail = {
      key: rec.key,
      cells: [],
      cohorts: [{ id: 'C1', bgg: 7.9, churn: 1.2 }],
      poll: [
        { p: 2, min: 30, waitSec: 25, best: 30, rec: 60, notRec: 10, verdict: 'recommended' },
        { p: 3, min: 30, waitSec: 45, best: 45, rec: 45, notRec: 10, verdict: 'best' },
        { p: 4, min: 30, waitSec: 65, best: 48, rec: 42, notRec: 10, verdict: 'best' },
        { p: 5, min: 30, waitSec: 85, best: 35, rec: 50, notRec: 15, verdict: 'recommended' },
      ],
      frictions: [],
      targetOpt: {
        optimal: [24, 20, 18, 16, 16],
        monotonic: [24, 20, 18, 16, 16],
        atBounds: [false, false, false, false, false],
        range: [10, 30],
      },
      targetCurves: curves,
    };

    // No override returns unmodified
    const unchanged = applyTargetOverrides(rec, detail, {});
    expect(unchanged.isOverridden).toBe(false);
    expect(unchanged.record).toBe(rec);

    // Override 2P from 24 -> 22: pm drops by 5 on 1/4 primary counts => -1.25 AI5; bggDelta shifts
    // total BGG by -0.10. `bggNorm100` must anchor to `cqrBgg` (7.45 -> 7.35 => 87.00).
    const applied = applyTargetOverrides(rec, detail, { 2: 22 });
    expect(applied.isOverridden).toBe(true);
    expect(applied.activeTargets).toEqual([22, 20, 18, 16, 16]);
    expect(applied.record.ai.eb5).toBeCloseTo(83.75, 2);
    expect(applied.record.audience.coalition).toBeCloseTo(7.6, 3);
    expect(applied.record.audience.cqrBgg).toBeCloseTo(7.35, 3);
    expect(applied.record.audience.bggNorm100).toBeCloseTo(87.0, 2);
    expect(applied.record.audience.probBgg750).toBeDefined();
    expect(applied.record.audience.probBgg750!).toBeLessThan(0.45);
    expect(applied.record.audience.probBgg785!).toBeLessThan(0.1);
    expect(applied.record.jointScore5p).toBeCloseTo(0.55 * 83.75 + 0.45 * 87.0, 2);
    expect(applied.detail?.cells[0]?.t).toBe(22);
    expect(applied.detail?.poll[0]?.min).toBeLessThan(30);
    // `ai.p95` must match backend `max_p95` contract (max across 2P..5P cells, NOT mean).
    // Here 2P dropped to p95=48 while 3P/4P/5P remain at p95=56 -> max=56 (mean would be 54).
    expect(applied.detail?.cells.map((c) => c.p95)).toEqual([48, 56, 56, 56]);
    expect(applied.record.ai.p95).toBe(56);

    // Explicitly verify asymmetric per-player p95 values use max (91), not average (68).
    const asymCurves: TargetCurvePoint[] = [
      { ...makePoint(2, 24, true, 85, 36, 0), p95: 52 },
      { ...makePoint(2, 22, false, 82, 34, -0.02), p95: 48 },
      { ...makePoint(3, 20, true, 85, 40, 0), p95: 60 },
      { ...makePoint(4, 18, true, 85, 44, 0), p95: 68 },
      { ...makePoint(5, 16, true, 85, 52, 0), p95: 91 },
    ];
    const asymApplied = applyTargetOverrides(
      rec,
      { ...detail, targetCurves: asymCurves },
      { 2: 22 },
    );
    expect(asymApplied.detail?.cells.map((c) => c.p95)).toEqual([48, 60, 68, 91]);
    expect(asymApplied.record.ai.p95).toBe(91);
    expect(semanticPriorityCellKey(rec.axes, 2, 22)).toBe(
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|canon5|remove-only|reshuffle|5|mandatory|off|blind-top|blind-deck|off|off|off|off|off|board-only|own-goal-only|standard|2|22',
    );
    const canon = canonicalizeAxesForPriorityQueue({
      ...rec.axes,
      know_how_override: undefined,
      deck_exhaustion: undefined,
      move_steps: '5',
      power_use: 'optional',
      fresh_hex: 'once-per-turn',
      goal_swap: 'draw2-pick1',
      market_mode: 'open-3',
      chapters_mode: 'three-act-33-66',
      side_hustle_mode: 'luck-only',
      greed_reinvention: 'on',
      last_lap_finale: 'on',
      mid_stride_play: 'on',
      creativity_mode: 'board-or-market',
      faith_mode: 'table-goal-fallback',
      two_player_mode: 'twin-explorers-sum',
    });
    expect(Object.values(canon).every((val) => val !== undefined)).toBe(true);
    expect(semanticPriorityCellKey(canon, 2, 22)).toBe(
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|canon5|remove-and-draw|reshuffle|5|optional|once-per-turn|draw2-pick1|open-3|three-act-33-66|luck-only|on|on|on|board-or-market|table-goal-fallback|twin-explorers-sum|2|22',
    );
  });

  it('covers helper edge cases: targetOpt lookup, decoupled detection, bounds, equality, and serialization', () => {
    const opt: NonNullable<JointConfigDetail['targetOpt']> = {
      optimal: [24, 20, 18, 16, 15],
      monotonic: [24, 20, 18, 16, 15],
      atBounds: [false, false, false, false, true],
      range: [10, 30],
    };
    const recWithOpt = {
      key: 'base|0',
      bayes: { targetOpt: opt },
    } as unknown as JointRecord;
    const recOptKey = { key: 'base|opt' } as unknown as JointRecord;
    const recPlain = { key: 'base|0' } as unknown as JointRecord;

    expect(getRecordTargetOpt(null, null)).toBeNull();
    expect(getRecordTargetOpt(recWithOpt, null)).toBe(opt);
    expect(getRecordTargetOpt(recPlain, { targetOpt: opt } as JointConfigDetail)).toBe(opt);
    expect(isDecoupledTargetRecord(recWithOpt, null)).toBe(true);
    expect(isDecoupledTargetRecord(recOptKey, null)).toBe(true);
    expect(isDecoupledTargetRecord(recPlain, null)).toBe(false);
    expect(isDecoupledTargetRecord(null, null)).toBe(false);

    expect(formatTargetVector([24, 20, 18, 16, 15])).toBe('24/20/18/16');
    expect(formatTargetVector([24, 20, 18, 16, 15], '-')).toBe('24-20-18-16');

    expect(hasActiveTargetAtBound(null)).toBe(false);
    expect(hasActiveTargetAtBound(undefined)).toBe(false);
    // 5th slot (6P) is outside active 2P..5P slice
    expect(hasActiveTargetAtBound(opt)).toBe(false);
    expect(hasActiveTargetAtBound({ atBounds: [false, true, false, false, false] })).toBe(true);

    expect(monotonicDirectionLabel([18])).toBe('monotonic');
    expect(monotonicDirectionLabel([])).toBe('monotonic');

    expect(targetsEqual([], [])).toBe(true);
    expect(targetsEqual([], [24])).toBe(false);
    expect(targetsEqual([24, 20, 18, 16, 15], [24, 20, 18, 16, 12])).toBe(true);
    expect(targetsEqual([24, 20, 18, 16], [24, 21, 18, 16])).toBe(false);

    const sameShift = formatTargetShift([24, 20, 18, 16], [24, 20, 18, 16]);
    expect(sameShift.changed).toBe(false);
    expect(sameShift.compactDelta).toBe('0/0/0/0');
    const posShift = formatTargetShift([24, 20, 18, 16], [26, 20, 17, 19]);
    expect(posShift.changed).toBe(true);
    expect(posShift.compactDelta).toBe('+2/0/−1/+3');

    expect(parseTargetsParam(undefined)).toEqual({});
    expect(parseTargetsParam('24,20,18')).toEqual({});
    expect(parseTargetsParam('24,20,18,51')).toEqual({});
    expect(parseTargetsParam('24.5,20,18,16')).toEqual({});
    expect(serializeTargetsParam({ 2: 22 }, null)).toBeUndefined();
    expect(serializeTargetsParam({ 2: 22 }, [24, 20])).toBeUndefined();
  });

  it('handles missing/incomplete curves, fallback optPt selection, inverse bggDelta, missing CQR bands, and all 6 CQR exceedance regions', () => {
    const baseRec: JointRecord = {
      key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|canon5|remove-only||opt',
      id: 'v9-edge',
      label: 'edge',
      tags: [],
      coherent: true,
      okAll: true,
      axes: {
        board: 'open',
        turn_order: 'choice',
        hazards: 'physical-only',
        void_rule: 'optional-swap',
        hazard_move: 'stop',
        luck: 'draw3-keep3',
        sanctuary_slot: 'deviance',
        sanctuary_mode: 'perim-inhab',
        command: 'canon5',
        rules_weight: 5,
      },
      ai: {
        raw: 84,
        raw246: 84,
        eb246: 84,
        avgN: 24,
        skill: 75,
        pacing: 90,
        arc: 80,
        fairness: 85,
        turns: 38,
        p95: 54,
        sdPct: 1,
        lossPct: 10,
        ded: 0.1,
        vl: 0.2,
      },
      audience: {
        coalition: 7.6,
        bggNorm100: 92,
        coreBgg: 7.8,
        addrBgg: 7.5,
        buyerBgg: 7.4,
        churnPct: 1.5,
        strategy24p: 7.3,
        social46p: 7.2,
        lossAversion: 0.05,
        teachMin: 6,
        weight: 2.1,
        playTimeMin: 30,
        sweetMaxP: 5,
        bestAt: 'Best: 3P/4P',
        paretoAudience: false,
        frictions: [],
        cohorts: [{ id: 'C1', bgg: 7.8, churn: 1.0 }],
        poll: [
          { p: 2, min: 28, waitSec: 20, best: 30, rec: 60, notRec: 10, verdict: 'recommended' },
          { p: 6, min: 45, waitSec: 95, best: 20, rec: 50, notRec: 30, verdict: 'recommended' },
        ],
      },
      jointScore: 87.6,
      cells: [
        {
          p: 2,
          t: 24,
          n: 24,
          pm: 84,
          sk: 75,
          pc: 90,
          ar: 80,
          fr: 85,
          tr: 38,
          p95: 55,
          sd: 1,
          ls: 10,
          vl: 0.4,
          de: 0.2,
          ok: true,
        },
      ],
      cellCount: 4,
      jointParetoStd: false,
    };

    // 1. No detail / empty curves returns unmodified
    const noDetail = applyTargetOverrides(baseRec, undefined, { 2: 20 });
    expect(noDetail.isOverridden).toBe(false);
    expect(noDetail.detail).toBeNull();
    expect(noDetail.activeTargets).toBeNull();

    // 2. Incomplete curves (missing 5P) returns early with targetOpt preserved
    const incompleteDetail: JointConfigDetail = {
      key: baseRec.key,
      cells: [],
      cohorts: [],
      poll: [],
      frictions: [],
      targetOpt: {
        optimal: [24, 20, 18, 16, 15],
        monotonic: [24, 20, 18, 16, 15],
        atBounds: [false, false, false, false, false],
        range: [10, 30],
      },
      targetCurves: [makePoint(2, 24, true, 84, 38, 0)],
    };
    const incomplete = applyTargetOverrides(baseRec, incompleteDetail, { 2: 22 });
    expect(incomplete.isOverridden).toBe(false);
    expect(incomplete.activeTargets).toEqual([24, 20, 18, 16, 15]);

    // 3. Fallback optPt (no targetOpt & no isOpt on 3P -> pts[0]), missing bggDelta & p95,
    // turns <= 1 turnScale guard, out-of-range poll p=6, no cqrBgg/cqr80/cqr90, and unknown desired target
    const rawCurves: TargetCurvePoint[] = [
      { ...makePoint(2, 24, true, 84, 0.5, 0), bggDelta: undefined, p95: undefined },
      { ...makePoint(2, 20, false, 80, 0.5, -0.05), bggDelta: undefined, p95: undefined },
      { ...makePoint(3, 20, false, 84, 0.5, 0), p95: undefined },
      { ...makePoint(4, 18, true, 84, 0.5, 0), p95: undefined },
      { ...makePoint(5, 16, true, 84, 0.5, 0), p95: undefined },
    ];
    const noCqrDetail: JointConfigDetail = {
      key: baseRec.key,
      cells: baseRec.cells,
      cohorts: baseRec.audience.cohorts,
      poll: baseRec.audience.poll,
      frictions: [],
      targetCurves: rawCurves,
    };
    // Unknown desired target (99) falls back to optPt -> no diff
    expect(applyTargetOverrides(baseRec, noCqrDetail, { 2: 99 }).isOverridden).toBe(false);

    const noCqrApplied = applyTargetOverrides(baseRec, noCqrDetail, { 2: 20 });
    expect(noCqrApplied.isOverridden).toBe(true);
    expect(noCqrApplied.record.audience.cqrBgg).toBeUndefined();
    expect(noCqrApplied.detail?.cells[0]?.vl).toBe(0.4);
    expect(noCqrApplied.detail?.cells[0]?.de).toBe(0.2);
    // 2P inherits prev.p95=55; 3P has no prev cell so falls back to Math.round(turns * 1.45)
    expect(noCqrApplied.detail?.cells[0]?.p95).toBe(55);
    expect(noCqrApplied.detail?.cells[1]?.p95).toBe(1);
    // p=6 poll entry preserved untouched; turns <= 1 keeps ratio=1
    expect(noCqrApplied.detail?.poll[1]?.min).toBe(45);
    expect(noCqrApplied.detail?.poll[0]?.min).toBe(28);
    expect(noCqrApplied.record.audience.playTimeMin).toBe(30);

    // 4. Exercise ALL 6 quantile exceedance regions + cqrCatalogBgg across low/mid/high quantile bands:
    // Thresholds evaluated are 7.50 and 7.85:
    // - Band A: [q05=7.90, q10=7.95, q50=8.10, q90=8.30, q95=8.40] -> 7.50 <= k05 & 7.85 <= k05 (region 1)
    // - Band B: [q05=7.40, q10=7.60, q50=7.80, q90=7.90, q95=8.00] -> 7.50 in (k05, k10] (region 2), 7.85 in (k50, k90] (region 4)
    // - Band C: [q05=7.00, q10=7.20, q50=7.60, q90=7.80, q95=7.90] -> 7.50 in (k10, k50] (region 3), 7.85 in (k90, k95] (region 5)
    // - Band D: [q05=6.50, q10=6.70, q50=6.90, q90=7.10, q95=7.20] -> 7.50 > k95 & 7.85 > k95 (region 6)
    const cqrCurves: TargetCurvePoint[] = [
      makePoint(2, 24, true, 85, 36, 0),
      makePoint(2, 22, false, 84, 34, 0),
      makePoint(3, 20, true, 85, 38, 0),
      makePoint(4, 18, true, 85, 40, 0),
      makePoint(5, 16, true, 85, 42, 0),
    ];
    const cqrDetail: JointConfigDetail = {
      ...noCqrDetail,
      targetCurves: cqrCurves,
    };
    const bands: readonly {
      readonly cqrBgg: number;
      readonly cqr80: [number, number];
      readonly cqr90: [number, number];
    }[] = [
      { cqrBgg: 8.1, cqr80: [7.95, 8.3], cqr90: [7.9, 8.4] },
      { cqrBgg: 7.8, cqr80: [7.6, 7.9], cqr90: [7.4, 8.0] },
      { cqrBgg: 7.6, cqr80: [7.2, 7.8], cqr90: [7.0, 7.9] },
      { cqrBgg: 6.9, cqr80: [6.7, 7.1], cqr90: [6.5, 7.2] },
    ];
    const probs750: number[] = [];
    for (const band of bands) {
      const recWithBand: JointRecord = {
        ...baseRec,
        audience: {
          ...baseRec.audience,
          cqrBgg: band.cqrBgg,
          cqrCatalogBgg: band.cqrBgg - 0.05,
          cqr80: band.cqr80,
          cqr90: band.cqr90,
        },
      };
      const out = applyTargetOverrides(recWithBand, cqrDetail, { 2: 22 });
      expect(out.record.audience.cqrCatalogBgg).toBeCloseTo(band.cqrBgg - 0.05, 3);
      expect(out.record.audience.probBgg750).toBeGreaterThanOrEqual(0);
      expect(out.record.audience.probBgg750).toBeLessThanOrEqual(1);
      expect(out.record.audience.probBgg785).toBeLessThanOrEqual(out.record.audience.probBgg750!);
      probs750.push(out.record.audience.probBgg750!);
    }
    // Strictly decreasing exceedance probability as the quantile distribution shifts downward
    expect(probs750[0]!).toBeGreaterThan(probs750[1]!);
    expect(probs750[1]!).toBeGreaterThan(probs750[2]!);
    expect(probs750[2]!).toBeGreaterThan(probs750[3]!);
  });
});
