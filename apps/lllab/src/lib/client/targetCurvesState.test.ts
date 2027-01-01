import { describe, expect, it } from 'vitest';
import type { JointConfigDetail, TargetCurvePoint, TargetOpt } from '~/lib/domain/schemas';
import {
  isTargetCurvesActionAllowed,
  isTargetCurvesPending,
  resolveTargetCurvesDisplayDetail,
  resolveTargetCurvesDisplayTargetOpt,
} from './targetCurvesState';

function makeTargetOpt(optimal: [number, number, number, number, number]): TargetOpt {
  return {
    optimal,
    monotonic: optimal,
    range: [14, 24],
    atBounds: [false, false, false, false, false],
  };
}

function makeCurves(target: number): TargetCurvePoint[] {
  const base = {
    se: 1.5,
    ci90Lo: 69,
    ci90Hi: 75,
    sdPct: 5,
    skill: 70,
    pacing: 75,
    arc: 72,
    fairness: 80,
    lossPct: 8,
    pOk: 0.92,
    n: 8,
    isOpt: true,
  };
  return [
    { ...base, players: 2, target, pm: 72, jointP: 78, turns: 16 },
    { ...base, players: 3, target, pm: 71, jointP: 77, turns: 17 },
  ];
}

function makeDetail(key: string, target: number, withCurves = true): JointConfigDetail {
  return {
    key,
    cells: [],
    cohorts: [],
    poll: [],
    frictions: [],
    targetOpt: makeTargetOpt([target, target, target, target, target]),
    targetCurves: withCurves ? makeCurves(target) : [],
  };
}

describe('targetCurvesState', () => {
  it('retains previous curves only while pending, loads new config cleanly, and clears on missing/error settle', () => {
    const detailA = makeDetail('cfg-a', 18, true);
    const detailB = makeDetail('cfg-b', 22, true);
    const detailDEmpty = makeDetail('cfg-d', 20, false);

    let prev: JointConfigDetail | null = null;
    const step = (
      recordKey: string,
      detail: JointConfigDetail | null,
      detailPending: boolean,
      bayesTargetOpt: TargetOpt | null,
    ) => {
      const dd = resolveTargetCurvesDisplayDetail(detail, prev, recordKey, detailPending);
      prev = dd;
      return {
        dd,
        pending: isTargetCurvesPending(dd, recordKey, detailPending),
        tOpt: resolveTargetCurvesDisplayTargetOpt(dd, recordKey, bayesTargetOpt),
      };
    };

    const s1 = step('cfg-a', detailA, false, detailA.targetOpt ?? null);
    expect(s1.dd?.key).toBe('cfg-a');
    expect(s1.dd?.targetCurves?.length).toBe(2);
    expect(s1.pending).toBe(false);
    expect(s1.tOpt?.optimal).toEqual([18, 18, 18, 18, 18]);

    const s2 = step('cfg-b', null, true, makeTargetOpt([22, 22, 22, 22, 22]));
    expect(s2.dd?.key).toBe('cfg-a');
    expect(s2.pending).toBe(true);
    expect(s2.tOpt?.optimal).toEqual([18, 18, 18, 18, 18]);

    const s3 = step('cfg-b', detailB, false, detailB.targetOpt ?? null);
    expect(s3.dd?.key).toBe('cfg-b');
    expect(s3.dd?.targetCurves?.[0]?.target).toBe(22);
    expect(s3.pending).toBe(false);
    expect(s3.tOpt?.optimal).toEqual([22, 22, 22, 22, 22]);

    const s4 = step('cfg-c', null, true, null);
    expect(s4.dd?.key).toBe('cfg-b');
    expect(s4.pending).toBe(true);

    const s5 = step('cfg-c', null, false, null);
    expect(s5.dd).toBeNull();
    expect(s5.pending).toBe(false);
    expect(s5.tOpt).toBeNull();

    const s6 = step('cfg-d', detailDEmpty, false, makeTargetOpt([20, 20, 20, 20, 20]));
    expect(s6.dd?.key).toBe('cfg-d');
    expect(s6.dd?.targetCurves).toEqual([]);
    expect(s6.pending).toBe(false);
    expect(s6.tOpt?.optimal).toEqual([20, 20, 20, 20, 20]);

    const s7 = step(
      'cfg-e',
      {
        key: 'cfg-e',
        cells: [],
        cohorts: [],
        poll: [],
        frictions: [],
        targetCurves: makeCurves(19),
      },
      false,
      makeTargetOpt([19, 19, 19, 19, 19]),
    );
    expect(s7.dd?.key).toBe('cfg-e');
    expect(s7.tOpt?.optimal).toEqual([19, 19, 19, 19, 19]);
  });

  it('blocks steppers, chart clicks, and GPU submissions whenever curves are pending', () => {
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true })).toBe(true);
    expect(
      isTargetCurvesActionAllowed({
        isPending: false,
        hasHandler: true,
        isBusy: false,
        atEdge: false,
      }),
    ).toBe(true);
    expect(isTargetCurvesActionAllowed({ isPending: true, hasHandler: true })).toBe(false);
    expect(
      isTargetCurvesActionAllowed({
        isPending: true,
        hasHandler: true,
        isBusy: false,
        atEdge: false,
      }),
    ).toBe(false);
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: false })).toBe(false);
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true, isBusy: true })).toBe(
      false,
    );
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true, atEdge: true })).toBe(
      false,
    );
  });
});
