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
import { enrichRecordWithCqr, getLoadedCqrRuntimeModel } from './cqrRuntimeScorer';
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
}

export function stripRecordDetail(rec: JointRecord): JointRecord {
  return {
    ...rec,
    cellCount: rec.cells.length,
    cells: [],
    audience: {
      ...rec.audience,
      frictions: [],
      cohorts: [],
      poll: [],
    },
  };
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
  const cqrModel = getLoadedCqrRuntimeModel();
  const enriched = dataset.records.map((r) => enrichRecordWithCqr(r, cqrModel));
  const summaryRecords = enriched.map(stripRecordDetail);
  const byKey = new Map(enriched.map((r) => [r.key, r]));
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
