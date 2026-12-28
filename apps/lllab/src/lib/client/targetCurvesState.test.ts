import { createMemo, createRoot, createSignal, flush } from 'solid-js';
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

    const { displayDetail, pending, targetOpt, setState, dispose } = createRoot((d) => {
      const [state, setS] = createSignal<{
        recordKey: string;
        detail: JointConfigDetail | null;
        detailPending: boolean;
        bayesTargetOpt: TargetOpt | null;
      }>({
        recordKey: 'cfg-a',
        detail: detailA,
        detailPending: false,
        bayesTargetOpt: detailA.targetOpt ?? null,
      });

      const dd = createMemo<JointConfigDetail | null>((prev) =>
        resolveTargetCurvesDisplayDetail(
          state().detail,
          prev,
          state().recordKey,
          state().detailPending,
        ),
      );
      const isPend = createMemo(() =>
        isTargetCurvesPending(dd(), state().recordKey, state().detailPending),
      );
      const tOpt = createMemo(() =>
        resolveTargetCurvesDisplayTargetOpt(dd(), state().recordKey, state().bayesTargetOpt),
      );

      return { displayDetail: dd, pending: isPend, targetOpt: tOpt, setState: setS, dispose: d };
    });

    try {
      flush();
      expect(displayDetail()?.key).toBe('cfg-a');
      expect(displayDetail()?.targetCurves?.length).toBe(2);
      expect(pending()).toBe(false);
      expect(targetOpt()?.optimal).toEqual([18, 18, 18, 18, 18]);

      // Switch to cfg-b while fetch is pending: keep cfg-a mounted transiently, mark pending=true,
      // and keep displayed targetOpt aligned with cfg-a instead of mixing cfg-b targetOpt onto cfg-a curves.
      setState({
        recordKey: 'cfg-b',
        detail: null,
        detailPending: true,
        bayesTargetOpt: makeTargetOpt([22, 22, 22, 22, 22]),
      });
      flush();
      expect(displayDetail()?.key).toBe('cfg-a');
      expect(pending()).toBe(true);
      expect(targetOpt()?.optimal).toEqual([18, 18, 18, 18, 18]);

      // cfg-b settles loaded -> switches cleanly to cfg-b and unlocks interactions
      setState({
        recordKey: 'cfg-b',
        detail: detailB,
        detailPending: false,
        bayesTargetOpt: detailB.targetOpt ?? null,
      });
      flush();
      expect(displayDetail()?.key).toBe('cfg-b');
      expect(displayDetail()?.targetCurves?.[0]?.target).toBe(22);
      expect(pending()).toBe(false);
      expect(targetOpt()?.optimal).toEqual([22, 22, 22, 22, 22]);

      // Switch to cfg-c, fetch starts pending -> retains cfg-b momentarily
      setState({
        recordKey: 'cfg-c',
        detail: null,
        detailPending: true,
        bayesTargetOpt: null,
      });
      flush();
      expect(displayDetail()?.key).toBe('cfg-b');
      expect(pending()).toBe(true);

      // cfg-c fetch settles missing or failed (pending=false, detail=null) -> clears stale cfg-b immediately!
      setState({
        recordKey: 'cfg-c',
        detail: null,
        detailPending: false,
        bayesTargetOpt: null,
      });
      flush();
      expect(displayDetail()).toBeNull();
      expect(pending()).toBe(false);
      expect(targetOpt()).toBeNull();

      // Switch to cfg-d whose detail exists but has empty targetCurves -> adopts cfg-d (0 curves), no latching
      setState({
        recordKey: 'cfg-d',
        detail: detailDEmpty,
        detailPending: false,
        bayesTargetOpt: makeTargetOpt([20, 20, 20, 20, 20]),
      });
      flush();
      expect(displayDetail()?.key).toBe('cfg-d');
      expect(displayDetail()?.targetCurves).toEqual([]);
      expect(pending()).toBe(false);
      expect(targetOpt()?.optimal).toEqual([20, 20, 20, 20, 20]);

      // Fallback to record bayes targetOpt when detail matches recordKey but detail.targetOpt is omitted
      setState({
        recordKey: 'cfg-e',
        detail: {
          key: 'cfg-e',
          cells: [],
          cohorts: [],
          poll: [],
          frictions: [],
          targetCurves: makeCurves(19),
        },
        detailPending: false,
        bayesTargetOpt: makeTargetOpt([19, 19, 19, 19, 19]),
      });
      flush();
      expect(displayDetail()?.key).toBe('cfg-e');
      expect(targetOpt()?.optimal).toEqual([19, 19, 19, 19, 19]);
    } finally {
      dispose();
    }
  });

  it('blocks steppers, chart clicks, and GPU submissions whenever curves are pending', () => {
    // Loaded & ready -> allowed
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true })).toBe(true);
    expect(
      isTargetCurvesActionAllowed({
        isPending: false,
        hasHandler: true,
        isBusy: false,
        atEdge: false,
      }),
    ).toBe(true);

    // Pending transition (Config B axes with Config A curves) -> ALL actions strictly blocked
    expect(isTargetCurvesActionAllowed({ isPending: true, hasHandler: true })).toBe(false);
    expect(
      isTargetCurvesActionAllowed({
        isPending: true,
        hasHandler: true,
        isBusy: false,
        atEdge: false,
      }),
    ).toBe(false);

    // Missing handler, busy GPU queue, or min/max stepper edge -> blocked even when loaded
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: false })).toBe(false);
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true, isBusy: true })).toBe(
      false,
    );
    expect(isTargetCurvesActionAllowed({ isPending: false, hasHandler: true, atEdge: true })).toBe(
      false,
    );
  });
});
