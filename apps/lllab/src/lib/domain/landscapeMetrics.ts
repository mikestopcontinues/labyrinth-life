import type { JointRecord } from './schemas';

export type OptionConfidence = 'confident' | 'low' | 'estimated' | 'untested';

/**
 * Classifies how trustworthy a ruleset's measurements are so dropdowns and ladders
 * can keep every canonical option visible while dimming low-confidence or predicted entries.
 */
export function classifyConfidence(record: JointRecord | null): OptionConfidence {
  if (!record) return 'untested';
  if (record.bayes?.source === 'surrogate' || record.ai.avgN === 0) return 'estimated';
  if (record.ai.avgN < 18 || (record.bayes !== undefined && record.bayes.minCellN < 12)) {
    return 'low';
  }
  return 'confident';
}

export type DeltaMetricKey = 'eb5' | 'cqrBgg' | 'lossPct' | 'teachMin' | 'jointScore';

export function hasFull5PlayerCounts(rec: JointRecord): boolean {
  const count = rec.cellCount ?? rec.cells.length;
  return count >= 4 && rec.ai.eb5 !== undefined;
}

/** Canonical 2–6P sample-size-adjusted AI playability score (falls back to 2·4·6P only on older 3-count archives). */
export function aiMetricValue(rec: JointRecord): number {
  return rec.ai.eb5 ?? rec.ai.eb246;
}

/** Canonical 2–6P combined score (falls back to legacy jointScore only on older 3-count archives). */
export function jointScoreValue(rec: JointRecord): number {
  return rec.jointScore5p ?? rec.jointScore;
}

/** Canonical de-confounded BGG rating estimate (falls back to coalition only on older archives). */
export function bggRatingValue(rec: JointRecord): number {
  return rec.audience.cqrBgg ?? rec.audience.coalition;
}

export interface ScatterViewport {
  readonly xLo: number;
  readonly xHi: number;
  readonly xStep: number;
  readonly yLo: number;
  readonly yHi: number;
  readonly yStep: number;
}

function chooseNiceStep(span: number, maxTicks: number, candidates: readonly number[]): number {
  for (const step of candidates) {
    if (span / step <= maxTicks) return step;
  }
  return candidates[candidates.length - 1]!;
}

/**
 * Computes axis bounds zoomed tightly onto the Pareto frontier (with asymmetric context
 * below and left so near-frontier contenders remain visible). Gently expands to keep the
 * selected or baseline point in view when it sits near the frontier, while clipping far outliers.
 */
export function computeFrontierViewport(params: {
  readonly frontier: readonly JointRecord[];
  readonly fallbackRecords: readonly JointRecord[];
  readonly selected?: JointRecord | null;
  readonly baseline?: JointRecord | null;
}): ScatterViewport {
  const anchors = params.frontier.length > 0 ? params.frontier : params.fallbackRecords;
  if (anchors.length === 0) {
    return { xLo: 70, xHi: 90, xStep: 5, yLo: 7.0, yHi: 7.8, yStep: 0.2 };
  }

  let fMinX = Infinity;
  let fMaxX = -Infinity;
  let fMinY = Infinity;
  let fMaxY = -Infinity;
  for (const r of anchors) {
    const x = aiMetricValue(r);
    const y = bggRatingValue(r);
    if (x < fMinX) fMinX = x;
    if (x > fMaxX) fMaxX = x;
    if (y < fMinY) fMinY = y;
    if (y > fMaxY) fMaxY = y;
  }

  const fSpanX = Math.max(2.0, fMaxX - fMinX);
  const fSpanY = Math.max(0.12, fMaxY - fMinY);

  let rawXLo = fMinX - Math.max(1.5, fSpanX * 0.42);
  let rawXHi = fMaxX + Math.max(0.6, fSpanX * 0.16);
  let rawYLo = fMinY - Math.max(0.06, fSpanY * 0.42);
  let rawYHi = fMaxY + Math.max(0.03, fSpanY * 0.16);

  const maxReachX = Math.max(7.0, fSpanX * 2.0);
  const maxReachY = Math.max(0.35, fSpanY * 2.2);
  for (const pt of [params.selected, params.baseline]) {
    if (!pt) continue;
    const x = aiMetricValue(pt);
    const y = bggRatingValue(pt);
    if (
      fMinX - x <= maxReachX &&
      x - fMaxX <= maxReachX &&
      fMinY - y <= maxReachY &&
      y - fMaxY <= maxReachY
    ) {
      if (x < rawXLo + 0.4) rawXLo = x - 0.8;
      if (x > rawXHi - 0.3) rawXHi = x + 0.6;
      if (y < rawYLo + 0.02) rawYLo = y - 0.04;
      if (y > rawYHi - 0.02) rawYHi = y + 0.03;
    }
  }

  const xStep = chooseNiceStep(rawXHi - rawXLo, 8, [0.5, 1, 2, 5, 10]);
  const yStep = chooseNiceStep(rawYHi - rawYLo, 7, [0.02, 0.05, 0.1, 0.2, 0.5]);

  const xLo = Math.round(Math.floor(rawXLo / xStep) * xStep * 100) / 100;
  const xHi = Math.round(Math.ceil(rawXHi / xStep) * xStep * 100) / 100;
  const yLo = Math.round(Math.floor(rawYLo / yStep) * yStep * 1000) / 1000;
  const yHi = Math.round(Math.ceil(rawYHi / yStep) * yStep * 1000) / 1000;

  return { xLo, xHi, xStep, yLo, yHi, yStep };
}

export interface EligibilityFilter {
  readonly requireCoherent: boolean;
  readonly requireGatePass: boolean;
  readonly maxDeadEndDodge: number | null;
  readonly boardFilter: string;
  readonly turnOrderFilter: string;
  readonly minAvgN: number;
}

export const DEFAULT_ELIGIBILITY: EligibilityFilter = {
  requireCoherent: true,
  requireGatePass: true,
  maxDeadEndDodge: null,
  boardFilter: 'all',
  turnOrderFilter: 'all',
  minAvgN: 0,
};

export interface ExclusionInfo {
  readonly excluded: boolean;
  readonly reasons: readonly string[];
}

export function classifyEligibility(rec: JointRecord, filter: EligibilityFilter): ExclusionInfo {
  const reasons: string[] = [];
  if (filter.requireCoherent && !rec.coherent)
    reasons.push('invalid combo (0-pt void + optional swap)');
  if (filter.requireGatePass && !rec.okAll) reasons.push('failed playability check');
  if (filter.maxDeadEndDodge !== null && rec.ai.ded > filter.maxDeadEndDodge) {
    reasons.push(`Dead-end dodges ${rec.ai.ded.toFixed(2)} > ${filter.maxDeadEndDodge.toFixed(2)}`);
  }
  if (filter.boardFilter !== 'all' && rec.axes.board !== filter.boardFilter) {
    reasons.push(`board ≠ ${filter.boardFilter}`);
  }
  if (filter.turnOrderFilter !== 'all' && rec.axes.turn_order !== filter.turnOrderFilter) {
    reasons.push(`turn order ≠ ${filter.turnOrderFilter}`);
  }
  if (filter.minAvgN > 0 && rec.ai.avgN < filter.minAvgN) {
    reasons.push(`${rec.ai.avgN} games < ${filter.minAvgN} min`);
  }
  return { excluded: reasons.length > 0, reasons };
}

/**
 * Rough SE proxy on a 0-100 composite score from paired CRN match sample count N.
 * Used strictly for visual uncertainty whiskers and opacity — never presented as exact CI.
 */
export function approxScoreSe(avgN: number): number {
  const n = Math.max(4, avgN);
  return 16 / Math.sqrt(n);
}

export function metricValue(rec: JointRecord, key: DeltaMetricKey): number {
  switch (key) {
    case 'eb5':
      return aiMetricValue(rec);
    case 'cqrBgg':
      return bggRatingValue(rec);
    case 'lossPct':
      return rec.ai.lossPct;
    case 'teachMin':
      return rec.audience.teachMin;
    case 'jointScore':
      return jointScoreValue(rec);
    default: {
      const exhaustive: never = key;
      return exhaustive;
    }
  }
}

/** Computes exact non-dominated Pareto step frontier maximizing 2–6P AI playability and BGG Rating. */
export function computeParetoFrontier(records: readonly JointRecord[]): readonly JointRecord[] {
  const sorted = records.toSorted((a, b) => {
    const dx = aiMetricValue(b) - aiMetricValue(a);
    if (dx !== 0) return dx;
    return bggRatingValue(b) - bggRatingValue(a);
  });
  const frontier: JointRecord[] = [];
  let maxAud = -Infinity;
  for (const r of sorted) {
    const val = bggRatingValue(r);
    if (val > maxAud) {
      frontier.push(r);
      maxAud = val;
    }
  }
  return frontier.toSorted((a, b) => aiMetricValue(a) - aiMetricValue(b));
}

export function formatSigned(val: number, decimals = 2): string {
  const fixed = Math.abs(val).toFixed(decimals);
  if (Math.abs(val) < Math.pow(10, -decimals) / 2) return `0.${'0'.repeat(decimals)}`;
  return val > 0 ? `+${fixed}` : `−${fixed}`;
}
