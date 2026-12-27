import type { ConvergencePoint } from './schemas';

export interface ConvergenceRegimeShift {
  readonly index: number;
  readonly iteration: number;
  readonly prevMeasuredConfigs: number | null;
  readonly measuredConfigs: number;
  readonly shortLabel: string;
  readonly direction: 'narrowed' | 'expanded' | 'note';
  readonly eventNote: string | null;
}

export function formatCompactConfigCount(n: number): string {
  if (n >= 10_000) {
    const k = n / 1000;
    return `${k >= 100 ? k.toFixed(0) : k.toFixed(1)}k`;
  }
  return n.toLocaleString('en-US');
}

/**
 * Detects meaningful active-grid regime shifts across a Search Convergence series.
 * Triggers whenever an explicit `eventNote` is attached OR when `measuredConfigs`
 * changes abruptly (drops by >=25%, or jumps by >=50% and >=200 configs), ignoring
 * normal incremental +1..+20 batch growth.
 */
export function detectConvergenceRegimeShifts(
  history: readonly ConvergencePoint[],
): readonly ConvergenceRegimeShift[] {
  const shifts: ConvergenceRegimeShift[] = [];

  for (let i = 0; i < history.length; i++) {
    const cur = history[i]!;
    const prev = i > 0 ? history[i - 1]! : null;
    const note = cur.eventNote?.trim() || null;

    const prevCount = prev?.measuredConfigs ?? null;
    const curCount = cur.measuredConfigs;
    const droppedSharply = prevCount !== null && prevCount > 0 && curCount < prevCount * 0.75;
    const jumpedSharply =
      prevCount !== null &&
      prevCount > 0 &&
      curCount > prevCount * 1.5 &&
      curCount - prevCount >= 200;

    if (!note && !droppedSharply && !jumpedSharply) continue;

    let direction: ConvergenceRegimeShift['direction'] = 'note';
    let shortLabel = `#${cur.iteration}`;
    if (prevCount !== null && prevCount !== curCount) {
      direction = curCount < prevCount ? 'narrowed' : 'expanded';
      shortLabel = `${formatCompactConfigCount(prevCount)} → ${formatCompactConfigCount(curCount)}`;
    } else if (note) {
      shortLabel = `${formatCompactConfigCount(curCount)} grid`;
    }

    shifts.push({
      index: i,
      iteration: cur.iteration,
      prevMeasuredConfigs: prevCount,
      measuredConfigs: curCount,
      shortLabel,
      direction,
      eventNote: note,
    });
  }

  return shifts;
}
