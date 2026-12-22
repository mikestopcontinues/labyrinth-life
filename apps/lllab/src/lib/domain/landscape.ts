import {
  CANONICAL_AXIS_VALUES,
  compareTargetAxisValues,
  EDITABLE_AXES,
  isZeroTensionHazard,
  readRecordAxisValue,
  type EditableAxisKey,
} from './ruleset';
import type { JointRecord } from './schemas';

export type AiMetricMode = 'eb246' | 'eb5' | 'raw';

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

export type DeltaMetricKey =
  | 'eb246'
  | 'eb5'
  | 'raw'
  | 'coalition'
  | 'cqrBgg'
  | 'lossPct'
  | 'teachMin'
  | 'jointScore';

export function hasFull5PlayerCounts(rec: JointRecord): boolean {
  const count = rec.cellCount ?? rec.cells.length;
  return count >= 5 && rec.ai.eb5 !== undefined;
}

export function aiMetricValue(rec: JointRecord, mode: AiMetricMode): number {
  switch (mode) {
    case 'eb246':
      return rec.ai.eb246;
    case 'eb5':
      return rec.ai.eb5 ?? rec.ai.eb246;
    case 'raw':
      return rec.ai.raw;
    default: {
      const exhaustive: never = mode;
      return exhaustive;
    }
  }
}

export function jointScoreForMode(rec: JointRecord, mode: AiMetricMode): number {
  return mode === 'eb5' ? (rec.jointScore5p ?? rec.jointScore) : rec.jointScore;
}

export type AudienceLensKey =
  | 'coalition'
  | 'cqrBgg'
  | 'probBgg750'
  | 'coreBgg'
  | 'strategy24p'
  | 'social46p'
  | 'buyerBgg'
  | 'negChurn';

export const AUDIENCE_LENSES: readonly {
  readonly key: AudienceLensKey;
  readonly label: string;
  readonly shortLabel: string;
  readonly axisLabel: string;
  readonly decimals: number;
}[] = [
  {
    key: 'coalition',
    label: 'Expected BGG Rating (Legacy)',
    shortLabel: 'BGG Rating',
    axisLabel: 'Expected BGG Rating',
    decimals: 3,
  },
  {
    key: 'cqrBgg',
    label: 'Recalibrated BGG (1,078g CQR)',
    shortLabel: 'Recal. BGG (CQR)',
    axisLabel: 'Recalibrated Standalone BGG (CQR)',
    decimals: 3,
  },
  {
    key: 'probBgg750',
    label: 'Breakout Odds P(BGG ≥ 7.50)',
    shortLabel: 'P(≥7.50) %',
    axisLabel: 'Breakout Probability P(BGG ≥ 7.50) %',
    decimals: 1,
  },
  {
    key: 'coreBgg',
    label: 'Core Players',
    shortLabel: 'Core',
    axisLabel: 'Core Players BGG',
    decimals: 3,
  },
  {
    key: 'strategy24p',
    label: '2–4P Strategy Players',
    shortLabel: '2–4P Strategy',
    axisLabel: '2–4P Strategy BGG',
    decimals: 3,
  },
  {
    key: 'social46p',
    label: '4–6P Social Players',
    shortLabel: '4–6P Social',
    axisLabel: '4–6P Social BGG',
    decimals: 3,
  },
  {
    key: 'buyerBgg',
    label: 'Likely Buyers',
    shortLabel: 'Buyers',
    axisLabel: 'Likely Buyers BGG',
    decimals: 3,
  },
  {
    key: 'negChurn',
    label: 'Player Retention (−Bounce%)',
    shortLabel: 'Retention',
    axisLabel: '−Predicted Bounce %',
    decimals: 2,
  },
];

export function audienceLensValue(rec: JointRecord, lens: AudienceLensKey): number {
  switch (lens) {
    case 'coalition':
      return rec.audience.coalition;
    case 'cqrBgg':
      return rec.audience.cqrBgg ?? rec.audience.coalition;
    case 'probBgg750':
      return (rec.audience.probBgg750 ?? 0) * 100;
    case 'coreBgg':
      return rec.audience.coreBgg;
    case 'strategy24p':
      return rec.audience.strategy24p;
    case 'social46p':
      return rec.audience.social46p;
    case 'buyerBgg':
      return rec.audience.buyerBgg;
    case 'negChurn':
      return -rec.audience.churnPct;
    default: {
      const exhaustive: never = lens;
      return exhaustive;
    }
  }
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
  if (isZeroTensionHazard(rec.axes.hazards)) {
    reasons.push('no hazard stakes');
  }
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
    case 'eb246':
      return rec.ai.eb246;
    case 'eb5':
      return rec.ai.eb5 ?? rec.ai.eb246;
    case 'raw':
      return rec.ai.raw;
    case 'coalition':
      return rec.audience.coalition;
    case 'cqrBgg':
      return rec.audience.cqrBgg ?? rec.audience.coalition;
    case 'lossPct':
      return rec.ai.lossPct;
    case 'teachMin':
      return rec.audience.teachMin;
    case 'jointScore':
      return rec.jointScore;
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
  readonly dEb: number;
  readonly dEb5: number;
  readonly dRaw: number;
  readonly dBgg: number;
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
    const candidates = index.byAxisRest.get(axis.key)?.get(restSig) ?? [];
    for (const target of candidates) {
      if (target.key === origin.key) continue;
      const toVal = readRecordAxisValue(target, axis.key);
      if (toVal === fromVal) continue;
      edges.push({
        axis: axis.key,
        axisLabel: axis.label,
        fromValue: fromVal,
        toValue: toVal,
        target,
        dEb: target.ai.eb246 - origin.ai.eb246,
        dEb5: (target.ai.eb5 ?? target.ai.eb246) - (origin.ai.eb5 ?? origin.ai.eb246),
        dRaw: target.ai.raw - origin.ai.raw,
        dBgg: target.audience.coalition - origin.audience.coalition,
        dCqrBgg:
          (target.audience.cqrBgg ?? target.audience.coalition) -
          (origin.audience.cqrBgg ?? origin.audience.coalition),
        dLoss: target.ai.lossPct - origin.ai.lossPct,
        dTeach: target.audience.teachMin - origin.audience.teachMin,
        dJoint: target.jointScore - origin.jointScore,
        dDed: target.ai.ded - origin.ai.ded,
      });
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

/** Computes exact non-dominated Pareto step frontier maximizing selected AI metric and audience lens. */
export function computeParetoFrontier(
  records: readonly JointRecord[],
  lens: AudienceLensKey = 'coalition',
  aiMode: AiMetricMode = 'eb246',
): readonly JointRecord[] {
  const xVal = (r: JointRecord) => aiMetricValue(r, aiMode);
  const sorted = records.toSorted((a, b) => {
    const dx = xVal(b) - xVal(a);
    if (dx !== 0) return dx;
    return audienceLensValue(b, lens) - audienceLensValue(a, lens);
  });
  const frontier: JointRecord[] = [];
  let maxAud = -Infinity;
  for (const r of sorted) {
    const val = audienceLensValue(r, lens);
    if (val > maxAud) {
      frontier.push(r);
      maxAud = val;
    }
  }
  return frontier.toSorted((a, b) => xVal(a) - xVal(b));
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
 * on EB246) plus the global EB246 leader, returning the top entries ranked strictly by EB246.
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
    if (r.ai.eb246 > globalMax) globalMax = r.ai.eb246;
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
    const eb = r.ai.eb246;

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
        if (target.ai.eb246 > eb) {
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

  peaks.sort((a, b) => b.record.ai.eb246 - a.record.ai.eb246);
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
