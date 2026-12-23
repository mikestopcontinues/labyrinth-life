import { describe, expect, it } from 'vitest';
import type { JointConfigDetail, JointRecord, TargetCurvePoint } from './schemas';
import {
  applyTargetOverrides,
  canonicalizeAxesForPriorityQueue,
  formatTargetShift,
  monotonicDirectionLabel,
  parseTargetsParam,
  semanticPriorityCellKey,
  serializeTargetsParam,
  stripTrailingTargetsFromLabel,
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
    expect(parseTargetsParam('22,20,18,16,15')).toEqual({ 2: 22, 3: 20, 4: 18, 5: 16, 6: 15 });
    expect(parseTargetsParam('bad')).toEqual({});
    expect(parseTargetsParam('2,20,18,16,15')).toEqual({});
    expect(serializeTargetsParam({}, [24, 20, 18, 16, 15])).toBeUndefined();
    expect(serializeTargetsParam({ 2: 22 }, [24, 20, 18, 16, 15])).toBe('22,20,18,16,15');
  });

  it('formats target shifts, monotonic direction labels, and strips trailing target suffixes from labels', () => {
    const shift = formatTargetShift([24, 20, 18, 16, 15], [21, 20, 17, 16, 16]);
    expect(shift.changed).toBe(true);
    expect(shift.compactDelta).toBe('−3/0/−1/0/+1');
    expect(monotonicDirectionLabel([24, 20, 18, 16, 15])).toBe('T₂ ≥ … ≥ T₆');
    expect(monotonicDirectionLabel([14, 16, 18, 20, 24])).toBe('T₂ ≤ … ≤ T₆');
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
      key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-only||opt',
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
        command: 'target5',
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
      cellCount: 5,
      jointParetoStd: true,
    };

    const optVec = [24, 20, 18, 16, 15] as const;
    const curves: TargetCurvePoint[] = [];
    for (let i = 0; i < 5; i++) {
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
        { p: 6, min: 30, waitSec: 105, best: 25, rec: 50, notRec: 25, verdict: 'recommended' },
      ],
      frictions: [],
      targetOpt: {
        optimal: [24, 20, 18, 16, 15],
        monotonic: [24, 20, 18, 16, 15],
        atBounds: [false, false, false, false, false],
        range: [10, 30],
      },
      targetCurves: curves,
    };

    // No override returns unmodified
    const unchanged = applyTargetOverrides(rec, detail, {});
    expect(unchanged.isOverridden).toBe(false);
    expect(unchanged.record).toBe(rec);

    // Override 2P from 24 -> 22: pm drops by 5 on 1/5 counts => -1.0 AI5; bggDelta is already
    // 1/5-weighted per player count so moving 2P from +0.05 to -0.05 shifts total BGG by -0.10.
    // `bggNorm100` must anchor to `cqrBgg` (7.45 -> 7.35 => 87.00), NOT legacy `coalition`!
    const applied = applyTargetOverrides(rec, detail, { 2: 22 });
    expect(applied.isOverridden).toBe(true);
    expect(applied.activeTargets).toEqual([22, 20, 18, 16, 15]);
    expect(applied.record.ai.eb5).toBeCloseTo(84.0, 2);
    expect(applied.record.audience.coalition).toBeCloseTo(7.6, 3);
    expect(applied.record.audience.cqrBgg).toBeCloseTo(7.35, 3);
    expect(applied.record.audience.bggNorm100).toBeCloseTo(87.0, 2);
    expect(applied.record.audience.probBgg750).toBeDefined();
    expect(applied.record.audience.probBgg750!).toBeLessThan(0.45);
    expect(applied.record.audience.probBgg785!).toBeLessThan(0.1);
    expect(applied.record.jointScore5p).toBeCloseTo(0.55 * 84.0 + 0.45 * 87.0, 2);
    expect(applied.detail?.cells[0]?.t).toBe(22);
    expect(applied.detail?.poll[0]?.min).toBeLessThan(30);
    expect(semanticPriorityCellKey(rec.axes, 2, 22)).toBe(
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-only|reshuffle|5|mandatory|off|blind-top|2|22',
    );
    const canon = canonicalizeAxesForPriorityQueue({
      ...rec.axes,
      know_how_override: undefined,
      deck_exhaustion: undefined,
      move_steps: '7',
      power_use: 'optional',
      fresh_hex: 'once-per-turn',
      goal_swap: 'draw2-pick1',
    });
    expect(Object.values(canon).every((val) => val !== undefined)).toBe(true);
    expect(semanticPriorityCellKey(canon, 2, 22)).toBe(
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-and-draw|reshuffle|7|optional|once-per-turn|draw2-pick1|2|22',
    );
  });
});
