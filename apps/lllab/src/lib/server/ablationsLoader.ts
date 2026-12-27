import 'server-only';
import path from 'node:path';
import * as v from 'valibot';
import {
  AblationExperimentSchema,
  AblationsIndexSchema,
  type AblationExperiment,
  type AblationsPayload,
} from '~/lib/domain/ablations';
import { getDataDir, listJsonFiles, readCachedJson, safeResolve } from './dataRoot';

export const ABLATIONS_SUBDIR = 'ablations';
export const ABLATIONS_INDEX_FILENAME = 'index.json';

export async function loadAblationsFromDir(dataDir: string): Promise<AblationsPayload> {
  const ablationsDir = safeResolve(dataDir, ABLATIONS_SUBDIR);
  if (!ablationsDir) {
    return { ready: false, updatedAt: null, index: [], experiments: [] };
  }

  const indexPath = safeResolve(ablationsDir, ABLATIONS_INDEX_FILENAME);
  if (!indexPath) {
    return { ready: false, updatedAt: null, index: [], experiments: [] };
  }

  const indexLoaded = await readCachedJson(indexPath, (raw) => v.parse(AblationsIndexSchema, raw));
  if (!indexLoaded) {
    return { ready: false, updatedAt: null, index: [], experiments: [] };
  }

  const loadedResults = await Promise.all(
    indexLoaded.data.experiments.map(async (entry) => {
      const expPath = safeResolve(ablationsDir, entry.file);
      if (!expPath) return null;
      const loaded = await readCachedJson(expPath, (raw) => v.parse(AblationExperimentSchema, raw));
      return loaded ? loaded.data : null;
    }),
  );
  const experiments: AblationExperiment[] = loadedResults.filter(
    (exp): exp is AblationExperiment => exp !== null,
  );

  return {
    ready: experiments.length > 0,
    updatedAt: indexLoaded.data.updatedAt,
    index: indexLoaded.data.experiments,
    experiments,
  };
}

export async function loadAblationsData(): Promise<AblationsPayload> {
  return loadAblationsFromDir(getDataDir());
}

export async function getAblationsFingerprintFromDir(dataDir: string): Promise<string> {
  const ablationsDir = path.join(dataDir, ABLATIONS_SUBDIR);
  const files = (await listJsonFiles(ablationsDir)).filter(
    (f) => !f.name.endsWith('.metadata.json'),
  );
  if (files.length === 0) return 'empty';
  return files.map((f) => `ab/${f.name}:${f.size}:${Math.floor(f.mtimeMs)}`).join('|');
}
