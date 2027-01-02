import {
  resolveSweepChaptersMode,
  resolveSweepCharmMode,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepGreedReinvention,
  resolveSweepPhilosophyMode,
  resolveSweepSideHustleMode,
  resolveSweepStealthMode,
  type SweepConfig,
} from './sweepSchemas';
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
  const largest = candidates[candidates.length - 1] ?? 1;
  if (!Number.isFinite(span) || span <= 0 || span / largest <= maxTicks) {
    return largest;
  }
  // Auto-scale by 10^k * {1, 2, 5} when an arbitrary-unit scatter exceeds the default step table.
  const raw = span / Math.max(1, maxTicks);
  const mag = Math.pow(10, Math.floor(Math.log10(raw)));
  for (const mult of [1, 2, 5, 10]) {
    const step = mult * mag;
    if (span / step <= maxTicks) return step;
  }
  return 10 * mag;
}

interface ScatterPoint2D {
  readonly x: number;
  readonly y: number;
}

interface NumericFrontierViewportParams {
  readonly anchors: readonly ScatterPoint2D[];
  readonly fallbackPoints: readonly ScatterPoint2D[];
  readonly focusPoints?: readonly ScatterPoint2D[];
  readonly emptyDefault?: ScatterViewport;
  readonly minSpanX?: number;
  readonly minSpanY?: number;
  readonly padLowRatioX?: number;
  readonly padHighRatioX?: number;
  readonly padLowRatioY?: number;
  readonly padHighRatioY?: number;
  readonly minPadLowX?: number;
  readonly minPadHighX?: number;
  readonly minPadLowY?: number;
  readonly minPadHighY?: number;
  readonly maxReachX?: number;
  readonly maxReachY?: number;
  readonly xSteps?: readonly number[];
  readonly ySteps?: readonly number[];
  readonly yClamp?: readonly [number, number];
}

function isFiniteScatterPoint(pt: ScatterPoint2D): boolean {
  return Number.isFinite(pt.x) && Number.isFinite(pt.y);
}

/**
 * Computes axis bounds zoomed tightly onto a Pareto frontier edge (with asymmetric lower-left
 * breathing room for near-frontier contenders). Gently expands to include nearby focus points
 * (selected / baseline) while clipping far-dominated outliers so the competitive edge stays readable.
 */
export function computeNumericFrontierViewport(
  params: NumericFrontierViewportParams,
): ScatterViewport {
  const finiteAnchors = params.anchors.filter(isFiniteScatterPoint);
  const pts =
    finiteAnchors.length > 0 ? finiteAnchors : params.fallbackPoints.filter(isFiniteScatterPoint);
  if (pts.length === 0) {
    return params.emptyDefault ?? { xLo: 70, xHi: 90, xStep: 5, yLo: 7.0, yHi: 7.8, yStep: 0.2 };
  }

  let fMinX = Infinity;
  let fMaxX = -Infinity;
  let fMinY = Infinity;
  let fMaxY = -Infinity;
  for (const pt of pts) {
    if (pt.x < fMinX) fMinX = pt.x;
    if (pt.x > fMaxX) fMaxX = pt.x;
    if (pt.y < fMinY) fMinY = pt.y;
    if (pt.y > fMaxY) fMaxY = pt.y;
  }

  const fSpanX = Math.max(params.minSpanX ?? 2.0, fMaxX - fMinX);
  const fSpanY = Math.max(params.minSpanY ?? 0.12, fMaxY - fMinY);

  let rawXLo = fMinX - Math.max(params.minPadLowX ?? 1.0, fSpanX * (params.padLowRatioX ?? 0.3));
  let rawXHi = fMaxX + Math.max(params.minPadHighX ?? 0.5, fSpanX * (params.padHighRatioX ?? 0.14));
  let rawYLo = fMinY - Math.max(params.minPadLowY ?? 0.04, fSpanY * (params.padLowRatioY ?? 0.3));
  let rawYHi =
    fMaxY + Math.max(params.minPadHighY ?? 0.02, fSpanY * (params.padHighRatioY ?? 0.14));

  const maxReachX = params.maxReachX ?? Math.max(6.0, fSpanX * 1.6);
  const maxReachY = params.maxReachY ?? Math.max(0.28, fSpanY * 1.8);
  const xNudgeLo = Math.max(0.5, fSpanX * 0.12);
  const xNudgeHi = Math.max(0.4, fSpanX * 0.1);
  const yNudgeLo = Math.max(0.025, fSpanY * 0.12);
  const yNudgeHi = Math.max(0.02, fSpanY * 0.1);

  for (const pt of params.focusPoints ?? []) {
    if (!Number.isFinite(pt.x) || !Number.isFinite(pt.y)) continue;
    if (
      fMinX - pt.x <= maxReachX &&
      pt.x - fMaxX <= maxReachX &&
      fMinY - pt.y <= maxReachY &&
      pt.y - fMaxY <= maxReachY
    ) {
      if (pt.x < rawXLo + xNudgeLo * 0.5) rawXLo = pt.x - xNudgeLo;
      if (pt.x > rawXHi - xNudgeHi * 0.5) rawXHi = pt.x + xNudgeHi;
      if (pt.y < rawYLo + yNudgeLo * 0.5) rawYLo = pt.y - yNudgeLo;
      if (pt.y > rawYHi - yNudgeHi * 0.5) rawYHi = pt.y + yNudgeHi;
    }
  }

  if (params.yClamp) {
    rawYLo = Math.max(params.yClamp[0], rawYLo);
    rawYHi = Math.min(params.yClamp[1], rawYHi);
  }

  const xStep = chooseNiceStep(rawXHi - rawXLo, 8, params.xSteps ?? [0.5, 1, 2, 5, 10]);
  const yStep = chooseNiceStep(rawYHi - rawYLo, 7, params.ySteps ?? [0.02, 0.05, 0.1, 0.2, 0.5]);

  const xLo = Math.round(Math.floor(rawXLo / xStep) * xStep * 100) / 100;
  const xHi = Math.round(Math.ceil(rawXHi / xStep) * xStep * 100) / 100;
  let yLo = Math.round(Math.floor(rawYLo / yStep) * yStep * 1000) / 1000;
  let yHi = Math.round(Math.ceil(rawYHi / yStep) * yStep * 1000) / 1000;
  if (params.yClamp) {
    yLo = Math.max(params.yClamp[0], yLo);
    yHi = Math.min(params.yClamp[1], yHi);
  }

  return { xLo, xHi, xStep, yLo, yHi, yStep };
}

function recordToScatterPoint(r: JointRecord): ScatterPoint2D {
  return {
    x: aiMetricValue(r),
    y: bggRatingValue(r),
  };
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
  const focusPoints: ScatterPoint2D[] = [];
  if (params.selected) focusPoints.push(recordToScatterPoint(params.selected));
  if (params.baseline) focusPoints.push(recordToScatterPoint(params.baseline));
  return computeNumericFrontierViewport({
    anchors: params.frontier.map(recordToScatterPoint),
    fallbackPoints: params.fallbackRecords.map(recordToScatterPoint),
    focusPoints,
  });
}

export interface EligibilityFilter {
  readonly requireCoherent: boolean;
  readonly requireGatePass: boolean;
  readonly maxDeadEndDodge: number | null;
  readonly boardFilter: string;
  readonly hazardMoveFilter: string;
  readonly minAvgN: number;
  readonly activeSweepOnly?: boolean;
}

export const DEFAULT_ELIGIBILITY: EligibilityFilter = {
  requireCoherent: true,
  requireGatePass: true,
  maxDeadEndDodge: null,
  boardFilter: 'all',
  hazardMoveFilter: 'all',
  minAvgN: 0,
  activeSweepOnly: false,
};

/**
 * Checks whether a ruleset matches `activeSweep.axes` using canonical optional-axis defaults
 * and conditional sanctuary slot activation (`sanctuary_mode` inactive when `slot === 'none'`,
 * `luck` inactive when `slot === 'luck'`, `philosophy_mode` inactive when `slot === 'philosophy'`).
 */
export function matchesActiveSweepConfig(
  rec: JointRecord,
  activeSweep: SweepConfig | null | undefined,
): boolean {
  if (!activeSweep) return false;
  const { axes } = activeSweep;
  const r = rec.axes;
  if (!axes.board.includes(r.board)) return false;
  if (!axes.hazard_move.includes(r.hazard_move)) return false;
  if (!axes.sanctuary_slot.includes(r.sanctuary_slot)) return false;
  if (r.sanctuary_slot !== 'none') {
    const allowedModes: readonly string[] =
      axes.sanctuary_mode.length > 0 ? axes.sanctuary_mode : ['self-or-perim'];
    const sm = r.sanctuary_mode || 'self-or-perim';
    if (sm === 'none' || !allowedModes.includes(sm)) return false;
  }
  if (r.sanctuary_slot !== 'luck') {
    const allowedLucks: readonly string[] = axes.luck.length > 0 ? axes.luck : ['draw3-keep3'];
    const lk = r.luck || 'draw3-keep3';
    if (lk === 'sanctuary' || !allowedLucks.includes(lk)) return false;
  }
  if (r.sanctuary_slot !== 'philosophy') {
    const phil = r.philosophy_mode || 'discard-blind-top';
    if (phil === 'sanctuary' || !resolveSweepPhilosophyMode(axes).includes(phil)) return false;
  }
  if (!axes.command.includes(r.command)) return false;
  if (!resolveSweepFreshHex(axes).includes(r.fresh_hex || 'off')) return false;
  if (!resolveSweepGoalSwap(axes).includes(r.goal_swap || 'draw2-pick1')) return false;
  if (!resolveSweepStealthMode(axes).includes(r.stealth_mode || 'white-only')) return false;
  if (!resolveSweepCharmMode(axes).includes(r.charm_mode || 'flip-only')) return false;
  if (!resolveSweepChaptersMode(axes).includes(r.chapters_mode || 'off')) return false;
  if (!resolveSweepSideHustleMode(axes).includes(r.side_hustle_mode || 'off')) return false;
  if (!resolveSweepGreedReinvention(axes).includes(r.greed_reinvention || 'on')) return false;
  return true;
}

/** Returns the maximum tested game count (`ai.avgN`) across `records`, or `0` when empty. */
export function maxTestedGames(records: readonly JointRecord[]): number {
  let max = 0;
  for (const r of records) {
    if (Number.isFinite(r.ai.avgN) && r.ai.avgN > max) max = r.ai.avgN;
  }
  return max;
}

export interface ExclusionInfo {
  readonly excluded: boolean;
  readonly reasons: readonly string[];
}

export function classifyEligibility(
  rec: JointRecord,
  filter: EligibilityFilter,
  activeSweepConfig?: SweepConfig | null,
): ExclusionInfo {
  const reasons: string[] = [];
  if (filter.requireCoherent && !rec.coherent) reasons.push('invalid defense slot combo');
  if (filter.requireGatePass && !rec.okAll) reasons.push('failed playability check');
  if (filter.activeSweepOnly && !matchesActiveSweepConfig(rec, activeSweepConfig)) {
    reasons.push('outside active sweep');
  }
  if (filter.maxDeadEndDodge !== null && rec.ai.ded > filter.maxDeadEndDodge) {
    reasons.push(`Dead-end dodges ${rec.ai.ded.toFixed(2)} > ${filter.maxDeadEndDodge.toFixed(2)}`);
  }
  if (filter.boardFilter !== 'all' && rec.axes.board !== filter.boardFilter) {
    reasons.push(`board ≠ ${filter.boardFilter}`);
  }
  if (filter.hazardMoveFilter !== 'all' && rec.axes.hazard_move !== filter.hazardMoveFilter) {
    reasons.push(`hazard move ≠ ${filter.hazardMoveFilter}`);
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
