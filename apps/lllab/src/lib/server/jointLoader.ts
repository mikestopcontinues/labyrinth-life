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
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';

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
  const [hasV9, hasV7] = await Promise.all([
    fileExists(safeResolve(dir, V9_JOINT_FILENAME)),
    fileExists(safeResolve(dir, V7_JOINT_FILENAME)),
  ]);
  const epochs: DatasetEpoch[] = [];
  if (hasV9) epochs.push('v9');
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
  };
}
