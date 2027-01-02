import { describe, expect, it } from 'vitest';
import type { ConvergencePoint } from './schemas';
import {
  detectConvergenceRegimeShifts,
  formatCompactConfigCount,
  formatConvergenceWindowLabel,
  rebaseConvergenceShifts,
  sliceConvergenceWindow,
} from './convergence';

function makePoint(
  iteration: number,
  measuredConfigs: number,
  eventNote?: string,
): ConvergencePoint {
  return {
    iteration,
    cumulativeGames: iteration * 1000,
    measuredConfigs,
    paretoHypervolume: 344,
    topEb5: 90.5,
    topJoint5: 88.0,
    topJoint5Ci90: [87.4, 88.5],
    frontierWidthMean: 1.1,
    timestamp: '2026-12-26T00:00:00Z',
    ...(eventNote ? { eventNote } : {}),
  };
}

describe('convergence regime shift detection', () => {
  it('ignores normal incremental config growth and detects abrupt shifts and event notes', () => {
    const history: ConvergencePoint[] = [
      makePoint(7100, 1140),
      makePoint(7105, 1148),
      makePoint(7112, 1152),
      makePoint(
        7113,
        96,
        'Narrowed active sweep grid 1,152 → 96 for N=720 Simplicity-vs-Pareto shootout',
      ),
      makePoint(7810, 96),
      makePoint(7811, 1152, 'Restored full 1,152-config grid + Wave-1 fixes'),
    ];

    const shifts = detectConvergenceRegimeShifts(history);
    expect(shifts).toHaveLength(2);
    expect(shifts[0]).toMatchObject({
      index: 3,
      iteration: 7113,
      prevMeasuredConfigs: 1152,
      measuredConfigs: 96,
      shortLabel: '1,152 → 96',
      direction: 'narrowed',
    });
    expect(shifts[0]?.eventNote).toContain('Narrowed active sweep grid');
    expect(shifts[1]).toMatchObject({
      index: 5,
      iteration: 7811,
      prevMeasuredConfigs: 96,
      measuredConfigs: 1152,
      shortLabel: '96 → 1,152',
      direction: 'expanded',
    });
  });

  it('detects sharp grid drops even without an explicit eventNote', () => {
    const history: ConvergencePoint[] = [makePoint(4460, 24371), makePoint(4471, 6175)];
    const shifts = detectConvergenceRegimeShifts(history);
    expect(shifts).toHaveLength(1);
    expect(shifts[0]?.shortLabel).toBe('24.4k → 6,175');
    expect(shifts[0]?.direction).toBe('narrowed');
    expect(shifts[0]?.eventNote).toBeNull();
    expect(formatCompactConfigCount(1152)).toBe('1,152');
    expect(formatCompactConfigCount(24371)).toBe('24.4k');
  });

  it('retains all points up to 1,000-round span, clips to 1,000-round floor up to 1,500, and clips to last 2/3 beyond 1,500', () => {
    const mkSpan = (maxIter: number, step = 100): ConvergencePoint[] => {
      const pts: ConvergencePoint[] = [];
      for (let iter = 0; iter <= maxIter; iter += step) {
        pts.push(makePoint(iter, 1000));
      }
      return pts;
    };

    // <= 2 points always preserved even when span > 1,000
    const twoPts = [makePoint(0, 1000), makePoint(4000, 1000)];
    expect(sliceConvergenceWindow(twoPts)).toEqual(twoPts);

    // 0..800 (span 800 <= 1000): unclipped
    const h800 = mkSpan(800);
    const w800 = sliceConvergenceWindow(h800);
    expect(w800).toHaveLength(h800.length);
    expect(formatConvergenceWindowLabel(h800, w800)).toBeNull();

    // 0..1200 (span 1200): 1,000-round floor keeps 200..1200
    const h1200 = mkSpan(1200);
    const w1200 = sliceConvergenceWindow(h1200);
    expect(w1200[0]?.iteration).toBe(200);
    expect(w1200[w1200.length - 1]?.iteration).toBe(1200);
    expect(formatConvergenceWindowLabel(h1200, w1200)).toBe('Latest 1,000 rounds · #200–#1,200');

    // 0..1500 (boundary): 1500 * 2/3 === 1000 -> keeps 500..1500
    const h1500 = mkSpan(1500);
    const w1500 = sliceConvergenceWindow(h1500);
    expect(w1500[0]?.iteration).toBe(500);
    expect(w1500[w1500.length - 1]?.iteration).toBe(1500);

    // 0..3600 (span 3600): exact last 2/3 keeps 1200..3600
    const h3600 = mkSpan(3600);
    const w3600 = sliceConvergenceWindow(h3600);
    expect(w3600[0]?.iteration).toBe(1200);
    expect(w3600[w3600.length - 1]?.iteration).toBe(3600);
    expect(formatConvergenceWindowLabel(h3600, w3600)).toBe('Latest 2/3 · #1,200–#3,600');

    // Sparse tail fallback always keeps at least 2 points
    const sparse = [makePoint(0, 1000), makePoint(100, 1000), makePoint(5000, 1000)];
    expect(sliceConvergenceWindow(sparse).map((p) => p.iteration)).toEqual([100, 5000]);
  });

  it('rebases full-history regime shifts cleanly and keeps a shift sitting on the window left edge', () => {
    const history: ConvergencePoint[] = [
      makePoint(0, 1000),
      makePoint(600, 200, 'Early narrow'),
      makePoint(1100, 200),
      makePoint(1200, 1000, 'Left-edge expansion'),
      makePoint(2400, 1000),
      makePoint(3600, 1000),
    ];
    const allShifts = detectConvergenceRegimeShifts(history);
    const windowHistory = sliceConvergenceWindow(history);
    expect(windowHistory[0]?.iteration).toBe(1200);

    const rebased = rebaseConvergenceShifts(allShifts, windowHistory);
    expect(rebased).toHaveLength(1);
    expect(rebased[0]).toMatchObject({
      index: 0,
      iteration: 1200,
      prevMeasuredConfigs: 200,
      measuredConfigs: 1000,
      shortLabel: '200 → 1,000',
      eventNote: 'Left-edge expansion',
    });
  });
});
