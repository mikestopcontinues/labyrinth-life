import 'server-only';
import { access } from 'node:fs/promises';
import * as v from 'valibot';
import {
  JointDatasetSchema,
  type DatasetEpoch,
  type JointConfigDetail,
  type JointDataset,
  type JointRecord,
} from '~/lib/domain/schemas';
import type { SweepConfig } from '~/lib/domain/sweep';
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';
import {
  computeCqrModelFingerprint,
  enrichRecordWithCqr,
  getLoadedCqrRuntimeModel,
} from './cqrRuntimeScorer';
import {
  fetchV9SqliteConfigDetails,
  fetchV9SqliteTunerNeighborhood,
  loadV9SqliteSnapshot,
  V9_SQLITE_FILENAME,
} from './v9SqliteLoader';

export const V9_JOINT_FILENAME = 'v9-joint-rules-audience.json';
export const V7_JOINT_FILENAME = 'v7-joint-rules-audience.json';
export const JOINT_FILENAME = V7_JOINT_FILENAME;

export interface LoadedJointDataset {
  readonly dataset: JointDataset;
  readonly summaryRecords: readonly JointRecord[];
  readonly byKey: ReadonlyMap<string, JointRecord>;
  readonly epoch: DatasetEpoch;
  readonly availableEpochs: readonly DatasetEpoch[];
  readonly mtimeIso: string;
  readonly size: number;
  readonly sourceFile: string;
  readonly isSqlite?: boolean;
  readonly activeSweepConfig?: SweepConfig | null;
  readonly cqrModelFingerprint?: string | null;
  readonly totalCoherentConfigs?: number;
  readonly totalPassingConfigs?: number;
}

const EMPTY_CELLS: JointRecord['cells'] = [];
const EMPTY_STRINGS: string[] = [];
const EMPTY_COHORTS: JointRecord['audience']['cohorts'] = [];
const EMPTY_POLL: JointRecord['audience']['poll'] = [];

export function stripRecordDetail(rec: JointRecord): JointRecord {
  return {
    ...rec,
    cellCount: rec.cells.length,
    cells: EMPTY_CELLS,
    audience: {
      ...rec.audience,
      frictions: EMPTY_STRINGS,
      cohorts: EMPTY_COHORTS,
      poll: EMPTY_POLL,
    },
  };
}

/**
 * Selects a bounded, stratified subset of summary records for SSR/RPC transport so
 * `seroval` stays well under V8's argument-spread limit (`sent.push(...fresh)`) while
 * preserving 100% of pinned anchors, Pareto frontier records, top passing configs across
 * every board, and a representative scatter cloud of the remaining search space.
 */
export function selectUiSummaryRecords(
  records: readonly JointRecord[],
  pinnedKeys: ReadonlySet<string>,
  maxRecords = 1_500,
): JointRecord[] {
  if (records.length <= maxRecords) return [...records];

  const chosen = new Map<string, JointRecord>();
  const add = (r: JointRecord) => {
    if (!chosen.has(r.key) && chosen.size < maxRecords) {
      chosen.set(r.key, r);
    }
  };

  // 1. Always preserve pinned keys (frontier across all boards, top peaks, W3 baseline, topConfigKey) & Pareto flags
  for (const r of records) {
    if (pinnedKeys.has(r.key) || r.jointParetoStd) {
      add(r);
    }
  }

  // Sort candidates by CQR-aligned 5P/standard joint score descending so per-board quotas capture true top rulesets
  const rankedRecords = [...records].toSorted(
    (a, b) => (b.jointScore5p ?? b.jointScore) - (a.jointScore5p ?? a.jointScore),
  );

  // 2. Top passing configs per board so every board filter has crisp frontier + dense top band
  const perBoardQuota = Math.max(80, Math.floor((maxRecords - chosen.size) / 6));
  const boardCounts = new Map<string, number>();
  for (const r of rankedRecords) {
    if (chosen.size >= maxRecords) break;
    if (!r.coherent || !r.okAll) continue;
    const b = r.axes.board;
    const c = boardCounts.get(b) ?? 0;
    if (c < perBoardQuota) {
      add(r);
      boardCounts.set(b, c + 1);
    }
  }

  // 3. Evenly strided sample across remaining passing and excluded records for full scatter shape
  const remainingPassing: JointRecord[] = [];
  const remainingExcluded: JointRecord[] = [];
  for (const r of rankedRecords) {
    if (chosen.has(r.key)) continue;
    if (r.coherent && r.okAll) remainingPassing.push(r);
    else remainingExcluded.push(r);
  }

  const remainingSlots = maxRecords - chosen.size;
  if (remainingSlots > 0) {
    const excludedQuota = Math.min(remainingExcluded.length, Math.floor(remainingSlots * 0.25));
    const passingQuota = Math.min(remainingPassing.length, remainingSlots - excludedQuota);

    if (passingQuota > 0) {
      const step = Math.max(1, remainingPassing.length / passingQuota);
      for (let i = 0; i < passingQuota; i++) {
        const rec = remainingPassing[Math.min(remainingPassing.length - 1, Math.floor(i * step))];
        if (rec) add(rec);
      }
    }
    if (excludedQuota > 0) {
      const step = Math.max(1, remainingExcluded.length / excludedQuota);
      for (let i = 0; i < excludedQuota; i++) {
        const rec = remainingExcluded[Math.min(remainingExcluded.length - 1, Math.floor(i * step))];
        if (rec) add(rec);
      }
    }
  }

  return [...chosen.values()];
}

export function extractConfigDetail(rec: JointRecord): JointConfigDetail {
  return {
    key: rec.key,
    cells: rec.cells,
    cohorts: rec.audience.cohorts,
    poll: rec.audience.poll,
    frictions: rec.audience.frictions,
  };
}

const cqrEnrichedCache = new WeakMap<object, WeakMap<JointRecord, JointRecord>>();

/**
 * Lazily enriches only the bounded UI subset with the 5-head CQR runtime model,
 * caching enriched record instances per `(cqrModel, record)` pair so repeat
 * snapshots skip unchanged GBDT inferences and preserve JS object identity for `seroval`.
 */
export function enrichUiRecordsWithCqr(
  records: readonly JointRecord[],
  sourceModelFingerprint?: string | null,
): JointRecord[] {
  const cqrModel = getLoadedCqrRuntimeModel();
  if (!cqrModel) return [...records];
  const activeFingerprint = computeCqrModelFingerprint(cqrModel);
  const canTrustPersisted =
    sourceModelFingerprint === activeFingerprint ||
    sourceModelFingerprint === cqrModel.featureSpecHash;

  let byRec = cqrEnrichedCache.get(cqrModel);
  if (!byRec) {
    byRec = new WeakMap();
    cqrEnrichedCache.set(cqrModel, byRec);
  }
  const out: JointRecord[] = [];
  for (const rec of records) {
    const hasCompleteCqr =
      rec.audience.cqrBgg !== undefined &&
      rec.audience.cqr80 !== undefined &&
      rec.audience.cqr90 !== undefined &&
      rec.audience.probBgg750 !== undefined &&
      rec.audience.probBgg785 !== undefined;
    if (canTrustPersisted && hasCompleteCqr) {
      out.push(rec);
      continue;
    }
    let enriched = byRec.get(rec);
    if (!enriched) {
      enriched = enrichRecordWithCqr(rec, cqrModel);
      byRec.set(rec, enriched);
    }
    out.push(enriched);
  }
  return out;
}

const derivedCache = new WeakMap<
  JointDataset,
  {
    summaryRecords: readonly JointRecord[];
    byKey: ReadonlyMap<string, JointRecord>;
  }
>();

function getDerived(dataset: JointDataset) {
  const hit = derivedCache.get(dataset);
  if (hit) return hit;
  const summaryRecords = dataset.records.map(stripRecordDetail);
  const byKey = new Map(dataset.records.map((r) => [r.key, r]));
  const computed = { summaryRecords, byKey };
  derivedCache.set(dataset, computed);
  return computed;
}

async function fileExists(fullPath: string | null): Promise<boolean> {
  if (!fullPath) return false;
  try {
    await access(fullPath);
    return true;
  } catch {
    return false;
  }
}

export async function listAvailableEpochs(): Promise<DatasetEpoch[]> {
  const dir = getDataDir();
  const [hasV9Sqlite, hasV9Json, hasV7] = await Promise.all([
    fileExists(safeResolve(dir, V9_SQLITE_FILENAME)),
    fileExists(safeResolve(dir, V9_JOINT_FILENAME)),
    fileExists(safeResolve(dir, V7_JOINT_FILENAME)),
  ]);
  const epochs: DatasetEpoch[] = [];
  if (hasV9Sqlite || hasV9Json) epochs.push('v9');
  if (hasV7) epochs.push('v7');
  return epochs;
}

export async function loadJointDataset(
  preferredEpoch?: DatasetEpoch,
): Promise<LoadedJointDataset | null> {
  const availableEpochs = await listAvailableEpochs();
  if (availableEpochs.length === 0) return null;

  const epoch: DatasetEpoch =
    preferredEpoch && availableEpochs.includes(preferredEpoch)
      ? preferredEpoch
      : availableEpochs[0]!;

  if (epoch === 'v9') {
    const sqliteSnap = loadV9SqliteSnapshot();
    if (sqliteSnap) {
      return {
        dataset: sqliteSnap.dataset,
        summaryRecords: sqliteSnap.summaryRecords,
        byKey: sqliteSnap.byKey,
        epoch: 'v9',
        availableEpochs,
        mtimeIso: sqliteSnap.mtimeIso,
        size: sqliteSnap.size,
        sourceFile: V9_SQLITE_FILENAME,
        isSqlite: true,
        activeSweepConfig: sqliteSnap.activeSweepConfig,
        cqrModelFingerprint: sqliteSnap.cqrModelFingerprint,
        totalCoherentConfigs: sqliteSnap.totalCoherentConfigs,
        totalPassingConfigs: sqliteSnap.totalPassingConfigs,
      };
    }
  }

  const filename = epoch === 'v9' ? V9_JOINT_FILENAME : V7_JOINT_FILENAME;
  const full = safeResolve(getDataDir(), filename);
  if (!full) return null;

  const loaded = await readCachedJson<JointDataset>(full, (raw) =>
    v.parse(JointDatasetSchema, raw),
  );
  if (!loaded) return null;
  const derived = getDerived(loaded.data);
  return {
    dataset: loaded.data,
    summaryRecords: derived.summaryRecords,
    byKey: derived.byKey,
    epoch,
    availableEpochs,
    mtimeIso: loaded.mtimeIso,
    size: loaded.size,
    sourceFile: filename,
    isSqlite: false,
    activeSweepConfig: null,
  };
}

export async function loadConfigDetailsForEpoch(
  keys: readonly string[],
  epoch?: DatasetEpoch,
): Promise<Record<string, JointConfigDetail>> {
  const joint = await loadJointDataset(epoch);
  if (!joint) return {};
  if (joint.isSqlite) {
    return fetchV9SqliteConfigDetails(keys);
  }
  const out: Record<string, JointConfigDetail> = {};
  for (const k of keys.slice(0, 24)) {
    const full = joint.byKey.get(k);
    if (full) out[k] = extractConfigDetail(full);
  }
  return out;
}

export async function loadTunerNeighborhoodForEpoch(
  focusKeys: readonly string[],
  epoch?: DatasetEpoch,
): Promise<{
  readonly records: JointRecord[];
  readonly details: Record<string, JointConfigDetail>;
}> {
  const joint = await loadJointDataset(epoch);
  if (!joint || !joint.isSqlite) {
    return { records: [], details: {} };
  }
  return fetchV9SqliteTunerNeighborhood(focusKeys);
}
