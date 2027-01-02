import type { ConvergencePoint } from './schemas';

const CONVERGENCE_MIN_RETAINED_ROUNDS = 1000;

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
 * Retains the most recent search convergence window cleanly without discontinuities:
 * keeps all points when `span <= 1000` (or `history.length <= 2`), otherwise keeps
 * `retainedSpan = Math.max(1000, span * (2 / 3))` rounds (`iteration >= maxIter - retainedSpan`),
 * falling back to the last 2 points if sparse iteration gaps leave fewer than 2 points.
 */
export function sliceConvergenceWindow(
  history: readonly ConvergencePoint[],
): readonly ConvergencePoint[] {
  if (history.length <= 2) return history;
  let minIter = Infinity;
  let maxIter = -Infinity;
  for (const pt of history) {
    if (pt.iteration < minIter) minIter = pt.iteration;
    if (pt.iteration > maxIter) maxIter = pt.iteration;
  }
  const span = maxIter - minIter;
  if (!Number.isFinite(span) || span <= CONVERGENCE_MIN_RETAINED_ROUNDS) return history;
  const retainedSpan = Math.max(CONVERGENCE_MIN_RETAINED_ROUNDS, span * (2 / 3));
  const cutoff = maxIter - retainedSpan;
  const sliced = history.filter((pt) => pt.iteration >= cutoff);
  return sliced.length >= 2 ? sliced : history.slice(-2);
}

/**
 * Formats a concise label describing the active convergence window when clipped.
 */
export function formatConvergenceWindowLabel(
  fullHistory: readonly ConvergencePoint[],
  windowHistory: readonly ConvergencePoint[],
): string | null {
  if (windowHistory.length < 2 || windowHistory.length >= fullHistory.length) return null;
  const firstFull = fullHistory[0]!.iteration;
  const lastFull = fullHistory[fullHistory.length - 1]!.iteration;
  const firstWin = windowHistory[0]!.iteration;
  const lastWin = windowHistory[windowHistory.length - 1]!.iteration;
  const fullSpan = lastFull - firstFull;
  const usesFloor = fullSpan * (2 / 3) <= CONVERGENCE_MIN_RETAINED_ROUNDS;
  const prefix = usesFloor ? 'Latest 1,000 rounds' : 'Latest 2/3';
  return `${prefix} · #${firstWin.toLocaleString('en-US')}–#${lastWin.toLocaleString('en-US')}`;
}

/**
 * Filters shifts detected on the full history down to `windowHistory` and remaps their
 * indices so a regime shift sitting right on the left edge of the window is preserved.
 */
export function rebaseConvergenceShifts(
  allShifts: readonly ConvergenceRegimeShift[],
  windowHistory: readonly ConvergencePoint[],
): readonly ConvergenceRegimeShift[] {
  if (windowHistory.length === 0 || allShifts.length === 0) return [];
  const indexByIter = new Map<number, number>();
  for (let i = 0; i < windowHistory.length; i++) {
    indexByIter.set(windowHistory[i]!.iteration, i);
  }
  const minIter = windowHistory[0]!.iteration;
  const out: ConvergenceRegimeShift[] = [];
  for (const shift of allShifts) {
    if (shift.iteration < minIter) continue;
    const mappedIdx = indexByIter.get(shift.iteration);
    if (mappedIdx === undefined) continue;
    out.push(mappedIdx === shift.index ? shift : { ...shift, index: mappedIdx });
  }
  return out;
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
