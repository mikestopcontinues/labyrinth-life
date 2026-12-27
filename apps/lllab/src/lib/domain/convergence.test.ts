import { describe, expect, it } from 'vitest';
import type { ConvergencePoint } from './schemas';
import { detectConvergenceRegimeShifts, formatCompactConfigCount } from './convergence';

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
});
