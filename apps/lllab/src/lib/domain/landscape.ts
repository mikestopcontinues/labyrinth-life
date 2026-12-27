import {
  CANONICAL_AXIS_VALUES,
  compareTargetAxisValues,
  EDITABLE_AXES,
  readRecordAxisValue,
  type EditableAxisKey,
} from './ruleset';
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

const AXIS_COUNT = EDITABLE_AXES.length;

function readAllAxisValues(rec: JointRecord): string[] {
  const vals: string[] = [];
  for (let i = 0; i < AXIS_COUNT; i++) {
    vals.push(readRecordAxisValue(rec, EDITABLE_AXES[i]!.key));
  }
  return vals;
}

function buildExcludedSignatures(vals: readonly string[]): string[] {
  const prefixes: string[] = [''];
  for (let i = 1; i < AXIS_COUNT; i++) {
    prefixes.push(i === 1 ? vals[0]! : `${prefixes[i - 1]!}|${vals[i - 1]!}`);
  }
  const suffixes: string[] = Array.from({ length: AXIS_COUNT }, () => '');
  for (let i = AXIS_COUNT - 2; i >= 0; i--) {
    suffixes[i] =
      i === AXIS_COUNT - 2 ? vals[AXIS_COUNT - 1]! : `${vals[i + 1]!}|${suffixes[i + 1]!}`;
  }
  const sigs: string[] = [];
  for (let i = 0; i < AXIS_COUNT; i++) {
    const pre = prefixes[i]!;
    const suf = suffixes[i]!;
    sigs.push(pre && suf ? `${pre}|${suf}` : pre || suf);
  }
  return sigs;
}

export function axisSignatureExcluding(rec: JointRecord, excluded: EditableAxisKey): string {
  let out = '';
  for (let i = 0; i < AXIS_COUNT; i++) {
    const axisKey = EDITABLE_AXES[i]!.key;
    if (axisKey === excluded) continue;
    const val = readRecordAxisValue(rec, axisKey);
    out = out ? `${out}|${val}` : val;
  }
  return out;
}

export interface NeighborEdge {
  readonly axis: EditableAxisKey;
  readonly axisLabel: string;
  readonly fromValue: string;
  readonly toValue: string;
  readonly target: JointRecord;
  readonly dEb5: number;
  readonly dCqrBgg: number;
  readonly dLoss: number;
  readonly dTeach: number;
  readonly dJoint: number;
  readonly dDed: number;
}

export interface DialLadderRow {
  readonly axis: EditableAxisKey;
  readonly label: string;
  readonly shortLabel: string;
  readonly currentValue: string;
  readonly values: readonly {
    readonly value: string;
    readonly observed: boolean;
    readonly isCurrent: boolean;
    readonly confidence: OptionConfidence;
    readonly record: JointRecord | null;
    readonly delta: number | null;
    readonly edge: NeighborEdge | null;
  }[];
  readonly bestEdge: NeighborEdge | null;
}

export interface LandscapeIndex {
  readonly byKey: ReadonlyMap<string, JointRecord>;
  readonly axisDomain: ReadonlyMap<EditableAxisKey, readonly string[]>;
  readonly byAxisRest: ReadonlyMap<EditableAxisKey, ReadonlyMap<string, readonly JointRecord[]>>;
  readonly excludedSigsByKey: ReadonlyMap<string, readonly string[]>;
}

export function buildLandscapeIndex(
  records: readonly JointRecord[],
  extraDomains?: Partial<Record<EditableAxisKey, readonly string[]>>,
): LandscapeIndex {
  const byKey = new Map<string, JointRecord>();
  const domainSets = new Map<EditableAxisKey, Set<string>>();
  const byAxisRest = new Map<EditableAxisKey, Map<string, JointRecord[]>>();
  const excludedSigsByKey = new Map<string, readonly string[]>();

  const restMaps: Map<string, JointRecord[]>[] = [];
  const domainArr: Set<string>[] = [];

  for (let i = 0; i < AXIS_COUNT; i++) {
    const axis = EDITABLE_AXES[i]!;
    const initial = new Set<string>(CANONICAL_AXIS_VALUES[axis.key]);
    const extra = extraDomains?.[axis.key];
    if (extra) {
      for (const val of extra) initial.add(val);
    }
    domainSets.set(axis.key, initial);
    domainArr.push(initial);
    const m = new Map<string, JointRecord[]>();
    byAxisRest.set(axis.key, m);
    restMaps.push(m);
  }

  for (const rec of records) {
    byKey.set(rec.key, rec);
    const vals = readAllAxisValues(rec);
    const sigs = buildExcludedSignatures(vals);
    excludedSigsByKey.set(rec.key, sigs);
    for (let i = 0; i < AXIS_COUNT; i++) {
      domainArr[i]!.add(vals[i]!);
      const restSig = sigs[i]!;
      const restMap = restMaps[i]!;
      const bucket = restMap.get(restSig);
      if (bucket) {
        bucket.push(rec);
      } else {
        restMap.set(restSig, [rec]);
      }
    }
  }

  const axisDomain = new Map<EditableAxisKey, readonly string[]>();
  for (const [key, set] of domainSets) {
    if (key === 'target_offset') {
      const arr = [...set];
      arr.sort(compareTargetAxisValues);
      axisDomain.set(key, arr);
    } else {
      const canonical = CANONICAL_AXIS_VALUES[key];
      const canonicalSet = new Set(canonical);
      const extras = [...set]
        .filter((v) => !canonicalSet.has(v))
        .toSorted((a, b) => a.localeCompare(b));
      axisDomain.set(key, [...canonical, ...extras]);
    }
  }

  return { byKey, axisDomain, byAxisRest, excludedSigsByKey };
}

const COUPLED_EXCLUDED: Partial<Record<EditableAxisKey, ReadonlySet<EditableAxisKey>>> = {
  sanctuary_slot: new Set(['sanctuary_slot', 'sanctuary_mode', 'luck', 'know_how_override']),
  void_rule: new Set(['void_rule', 'goal_swap']),
  market_mode: new Set(['market_mode', 'creativity_mode', 'goal_swap']),
};

function matchesCoupledRest(
  origin: JointRecord,
  cand: JointRecord,
  excluded: ReadonlySet<EditableAxisKey>,
): boolean {
  for (let i = 0; i < AXIS_COUNT; i++) {
    const k = EDITABLE_AXES[i]!.key;
    if (excluded.has(k)) continue;
    if (readRecordAxisValue(origin, k) !== readRecordAxisValue(cand, k)) return false;
  }
  return true;
}

export function getOneEditNeighbors(
  index: LandscapeIndex,
  origin: JointRecord,
): readonly NeighborEdge[] {
  const edges: NeighborEdge[] = [];
  const cachedSigs = index.excludedSigsByKey.get(origin.key);
  for (let i = 0; i < AXIS_COUNT; i++) {
    const axis = EDITABLE_AXES[i]!;
    const fromVal = readRecordAxisValue(origin, axis.key);
    const restSig = cachedSigs ? cachedSigs[i]! : axisSignatureExcluding(origin, axis.key);
    const exactCandidates = index.byAxisRest.get(axis.key)?.get(restSig) ?? [];
    const seenToVals = new Set<string>();

    const pushEdge = (target: JointRecord, toVal: string) => {
      seenToVals.add(toVal);
      edges.push({
        axis: axis.key,
        axisLabel: axis.label,
        fromValue: fromVal,
        toValue: toVal,
        target,
        dEb5: aiMetricValue(target) - aiMetricValue(origin),
        dCqrBgg: bggRatingValue(target) - bggRatingValue(origin),
        dLoss: target.ai.lossPct - origin.ai.lossPct,
        dTeach: target.audience.teachMin - origin.audience.teachMin,
        dJoint: jointScoreValue(target) - jointScoreValue(origin),
        dDed: target.ai.ded - origin.ai.ded,
      });
    };

    for (const target of exactCandidates) {
      if (target.key === origin.key) continue;
      const toVal = readRecordAxisValue(target, axis.key);
      if (toVal === fromVal || seenToVals.has(toVal)) continue;
      pushEdge(target, toVal);
    }

    // Fallback for coupled axes (Luck=Sanctuary, Void×GoalSwap, OpenMarket×Creativity/Crossroads3)
    // where a 1-edit transition necessarily updates a dependent axis simultaneously.
    const coupledExcl = COUPLED_EXCLUDED[axis.key];
    if (coupledExcl) {
      const bestByVal = new Map<string, JointRecord>();
      for (const cand of index.byKey.values()) {
        if (cand.key === origin.key) continue;
        const toVal = readRecordAxisValue(cand, axis.key);
        if (toVal === fromVal || seenToVals.has(toVal)) continue;
        if (!matchesCoupledRest(origin, cand, coupledExcl)) continue;
        if (
          axis.key === 'sanctuary_slot' &&
          toVal !== 'none' &&
          origin.axes.sanctuary_slot !== 'none' &&
          cand.axes.sanctuary_mode !== origin.axes.sanctuary_mode
        ) {
          continue;
        }
        const prev = bestByVal.get(toVal);
        if (!prev || jointScoreValue(cand) > jointScoreValue(prev)) {
          bestByVal.set(toVal, cand);
        }
      }
      for (const [toVal, target] of bestByVal) {
        pushEdge(target, toVal);
      }
    }
  }
  return edges;
}

export function buildDialLadder(
  index: LandscapeIndex,
  origin: JointRecord,
  deltaMetric: DeltaMetricKey,
): readonly DialLadderRow[] {
  const edges = getOneEditNeighbors(index, origin);
  const byAxis = new Map<EditableAxisKey, Map<string, NeighborEdge>>();
  for (const e of edges) {
    let m = byAxis.get(e.axis);
    if (!m) {
      m = new Map();
      byAxis.set(e.axis, m);
    }
    m.set(e.toValue, e);
  }
  const higherIsBetter = deltaMetric !== 'lossPct' && deltaMetric !== 'teachMin';

  return EDITABLE_AXES.map((axis) => {
    const domain = index.axisDomain.get(axis.key) ?? [];
    const currentValue = readRecordAxisValue(origin, axis.key);
    const edgeMap = byAxis.get(axis.key);

    let bestMeasuredEdge: NeighborEdge | null = null;
    let bestMeasuredScore = higherIsBetter ? -Infinity : Infinity;
    let bestFallbackEdge: NeighborEdge | null = null;
    let bestFallbackScore = higherIsBetter ? -Infinity : Infinity;

    const values = domain.map((val) => {
      const isCurrent = val === currentValue;
      const edge = edgeMap?.get(val) ?? null;
      const rec = isCurrent ? origin : (edge?.target ?? null);
      const confidence = classifyConfidence(rec);
      const delta = isCurrent
        ? 0
        : edge
          ? metricValue(edge.target, deltaMetric) - metricValue(origin, deltaMetric)
          : null;
      if (edge && delta !== null && edge.target.coherent && edge.target.okAll) {
        if (confidence !== 'estimated') {
          if (
            (higherIsBetter && delta > bestMeasuredScore) ||
            (!higherIsBetter && delta < bestMeasuredScore)
          ) {
            bestMeasuredScore = delta;
            bestMeasuredEdge = edge;
          }
        }
        if (
          (higherIsBetter && delta > bestFallbackScore) ||
          (!higherIsBetter && delta < bestFallbackScore)
        ) {
          bestFallbackScore = delta;
          bestFallbackEdge = edge;
        }
      }
      return {
        value: val,
        observed: isCurrent || edge !== null,
        isCurrent,
        confidence,
        record: rec,
        delta,
        edge,
      };
    });

    const bestEdge = bestMeasuredEdge ?? bestFallbackEdge;

    return {
      axis: axis.key,
      label: axis.label,
      shortLabel: axis.shortLabel,
      currentValue,
      values,
      bestEdge,
    };
  });
}

export interface DialLadderDisplayState {
  readonly metric: DeltaMetricKey;
  readonly rows: readonly DialLadderRow[];
}

/**
 * Resolves the rows rendered by `DialLadder`, preserving previous non-empty rows while an
 * uncached config's neighborhood is actively fetching for the same delta metric, while
 * immediately reflecting metric switches and revealing live rows once `pending` settles.
 */
export function resolveDialLadderDisplayState(
  prev: DialLadderDisplayState | undefined,
  rows: readonly DialLadderRow[],
  metric: DeltaMetricKey,
  pending: boolean,
): DialLadderDisplayState {
  if (pending && prev && prev.rows.length > 0 && prev.metric === metric) {
    return prev;
  }
  return { metric, rows };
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

export interface PeakEntry {
  readonly record: JointRecord;
  readonly isGlobal: boolean;
  readonly isLocalPeak: boolean;
  readonly unconfirmed: boolean;
  readonly neighborCount: number;
  readonly shrinkage: number;
}

/**
 * Finds local maxima (configs beating every observed coherent & gate-passing 1-edit neighbor
 * on 2–6P adjusted AI score) plus the global leader, returning the top entries ranked strictly by 2–6P AI score.
 */
export function findEbPeaks(
  records: readonly JointRecord[],
  index: LandscapeIndex,
  limit = 14,
): readonly PeakEntry[] {
  const eligible: JointRecord[] = [];
  let globalMax = -Infinity;
  for (const r of records) {
    if (!r.coherent || !r.okAll) continue;
    eligible.push(r);
    const eb = aiMetricValue(r);
    if (eb > globalMax) globalMax = eb;
  }
  if (eligible.length === 0) return [];

  const restMaps: (ReadonlyMap<string, readonly JointRecord[]> | undefined)[] = [];
  for (let i = 0; i < AXIS_COUNT; i++) {
    restMaps.push(index.byAxisRest.get(EDITABLE_AXES[i]!.key));
  }

  const peaks: PeakEntry[] = [];
  for (const r of eligible) {
    const cachedSigs = index.excludedSigsByKey.get(r.key);
    let beatsAll = true;
    let neighborCount = 0;
    const eb = aiMetricValue(r);

    for (let i = 0; i < AXIS_COUNT && beatsAll; i++) {
      const restMap = restMaps[i];
      if (!restMap) continue;
      const restSig = cachedSigs
        ? cachedSigs[i]!
        : axisSignatureExcluding(r, EDITABLE_AXES[i]!.key);
      const bucket = restMap.get(restSig);
      if (!bucket) continue;
      for (const target of bucket) {
        if (target.key === r.key || !target.coherent || !target.okAll) continue;
        neighborCount++;
        if (aiMetricValue(target) > eb) {
          beatsAll = false;
          break;
        }
      }
    }

    if (beatsAll && neighborCount >= 2) {
      peaks.push({
        record: r,
        isGlobal: eb === globalMax,
        isLocalPeak: true,
        unconfirmed: r.ai.avgN <= 36,
        neighborCount,
        shrinkage: eb - r.ai.raw,
      });
    }
  }

  peaks.sort((a, b) => aiMetricValue(b.record) - aiMetricValue(a.record));
  return peaks.slice(0, limit);
}

export function diffAxes(
  base: JointRecord,
  cand: JointRecord,
): readonly {
  readonly axis: EditableAxisKey;
  readonly label: string;
  readonly baseVal: string;
  readonly candVal: string;
}[] {
  const out: {
    axis: EditableAxisKey;
    label: string;
    baseVal: string;
    candVal: string;
  }[] = [];
  for (const axis of EDITABLE_AXES) {
    const baseVal = readRecordAxisValue(base, axis.key);
    const candVal = readRecordAxisValue(cand, axis.key);
    if (baseVal !== candVal) {
      out.push({ axis: axis.key, label: axis.label, baseVal, candVal });
    }
  }
  return out;
}

export function formatSigned(val: number, decimals = 2): string {
  const fixed = Math.abs(val).toFixed(decimals);
  if (Math.abs(val) < Math.pow(10, -decimals) / 2) return `0.${'0'.repeat(decimals)}`;
  return val > 0 ? `+${fixed}` : `−${fixed}`;
}
