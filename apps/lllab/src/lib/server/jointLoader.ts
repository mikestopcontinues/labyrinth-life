import 'server-only';
import * as v from 'valibot';
import { JointDatasetSchema, type JointDataset } from '~/lib/domain/schemas';
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';

export const JOINT_FILENAME = 'v7-joint-rules-audience.json';

export interface LoadedJointDataset {
  readonly dataset: JointDataset;
  readonly mtimeIso: string;
  readonly size: number;
  readonly sourceFile: string;
}

export async function loadJointDataset(): Promise<LoadedJointDataset | null> {
  const full = safeResolve(getDataDir(), JOINT_FILENAME);
  if (!full) return null;
  const loaded = await readCachedJson<JointDataset>(full, (raw) =>
    v.parse(JointDatasetSchema, raw),
  );
  if (!loaded) return null;
  return {
    dataset: loaded.data,
    mtimeIso: loaded.mtimeIso,
    size: loaded.size,
    sourceFile: JOINT_FILENAME,
  };
}
