import 'server-only';
import * as v from 'valibot';
import {
  JointDatasetSchema,
  type JointConfigDetail,
  type JointDataset,
  type JointRecord,
} from '~/lib/domain/schemas';
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';

export const JOINT_FILENAME = 'v7-joint-rules-audience.json';

export interface LoadedJointDataset {
  readonly dataset: JointDataset;
  readonly summaryRecords: readonly JointRecord[];
  readonly byKey: ReadonlyMap<string, JointRecord>;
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

let cachedDerivedFor: JointDataset | null = null;
let cachedDerived: {
  summaryRecords: readonly JointRecord[];
  byKey: ReadonlyMap<string, JointRecord>;
} | null = null;

function getDerived(dataset: JointDataset) {
  if (cachedDerivedFor === dataset && cachedDerived) return cachedDerived;
  const summaryRecords = dataset.records.map(stripRecordDetail);
  const byKey = new Map(dataset.records.map((r) => [r.key, r]));
  cachedDerivedFor = dataset;
  cachedDerived = { summaryRecords, byKey };
  return cachedDerived;
}

export async function loadJointDataset(): Promise<LoadedJointDataset | null> {
  const full = safeResolve(getDataDir(), JOINT_FILENAME);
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
    mtimeIso: loaded.mtimeIso,
    size: loaded.size,
    sourceFile: JOINT_FILENAME,
  };
}
