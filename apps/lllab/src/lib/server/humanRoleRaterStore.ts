import 'server-only';
import { copyFile, mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import * as v from 'valibot';
import {
  CalibrationPoolDocumentSchema,
  emptyHumanRoleRatingsStore,
  HumanRoleRatingsStoreSchema,
  normalizeRaterSlug,
  removeHumanRoleRating,
  RemoveHumanRoleRatingInputSchema,
  upsertHumanRoleRating,
  UpsertHumanRoleRatingInputSchema,
  type CalibrationPoolDocument,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
} from '~/lib/domain/humanRoleRater';
import { getAudienceDataDir, getDataDir, readCachedJson, safeResolve } from './dataRoot';

export const HUMAN_ROLE_POOL_FILENAME = 'human-role-calibration-pool.json';
export const HUMAN_ROLE_RATINGS_FILENAME = 'human-role-ratings.json';
export const HUMAN_ROLE_RATINGS_BAK_FILENAME = 'human-role-ratings.bak.json';

let writeQueue: Promise<void> = Promise.resolve();

function serializeWrite<T>(fn: () => Promise<T>): Promise<T> {
  const next = writeQueue.then(fn, fn);
  writeQueue = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

export async function loadHumanRoleCalibrationPool(
  dataDirOverride?: string,
): Promise<CalibrationPoolDocument | null> {
  const baseDir = dataDirOverride ?? getDataDir();
  const dropCandidates = [`audience/${HUMAN_ROLE_POOL_FILENAME}`, HUMAN_ROLE_POOL_FILENAME]
    .map((rel) => safeResolve(baseDir, rel))
    .filter((p): p is string => p !== null);

  const dropResults = await Promise.all(
    dropCandidates.map((full) =>
      readCachedJson(full, (raw) => v.parse(CalibrationPoolDocumentSchema, raw)),
    ),
  );
  const dropHit = dropResults.find((res) => res !== null);
  if (dropHit) return dropHit.data;

  if (!dataDirOverride) {
    const simsPath = safeResolve(getAudienceDataDir(), HUMAN_ROLE_POOL_FILENAME);
    if (simsPath) {
      const loaded = await readCachedJson(simsPath, (raw) =>
        v.parse(CalibrationPoolDocumentSchema, raw),
      );
      if (loaded) return loaded.data;
    }
  }
  return null;
}

function getRatingsFilePaths(dataDirOverride?: string) {
  const audienceDir = path.join(dataDirOverride ?? getDataDir(), 'audience');
  return {
    audienceDir,
    targetPath: path.join(audienceDir, HUMAN_ROLE_RATINGS_FILENAME),
    bakPath: path.join(audienceDir, HUMAN_ROLE_RATINGS_BAK_FILENAME),
  };
}

export async function loadHumanRoleRatingsStore(
  dataDirOverride?: string,
): Promise<HumanRoleRatingsStore> {
  const { targetPath } = getRatingsFilePaths(dataDirOverride);
  try {
    const raw = await readFile(targetPath, 'utf8');
    return v.parse(HumanRoleRatingsStoreSchema, JSON.parse(raw));
  } catch {
    return emptyHumanRoleRatingsStore();
  }
}

async function writeRatingsStoreAtomic(
  store: HumanRoleRatingsStore,
  dataDirOverride?: string,
): Promise<void> {
  const { audienceDir, targetPath, bakPath } = getRatingsFilePaths(dataDirOverride);
  await mkdir(audienceDir, { recursive: true });
  try {
    await copyFile(targetPath, bakPath);
  } catch {
    // First write or no previous file yet
  }
  const tmpPath = `${targetPath}.${process.pid}.${Date.now()}.${Math.random().toString(16).slice(2, 8)}.tmp`;
  await writeFile(tmpPath, `${JSON.stringify(store, null, 2)}\n`, 'utf8');
  await rename(tmpPath, targetPath);
}

export async function loadHumanRoleRaterBundle(dataDirOverride?: string): Promise<{
  readonly pool: CalibrationPoolDocument | null;
  readonly store: HumanRoleRatingsStore;
}> {
  const [pool, store] = await Promise.all([
    loadHumanRoleCalibrationPool(dataDirOverride),
    loadHumanRoleRatingsStore(dataDirOverride),
  ]);
  return { pool, store };
}

export async function saveHumanRoleRating(
  rawInput: unknown,
  dataDirOverride?: string,
): Promise<{ readonly store: HumanRoleRatingsStore; readonly entry: HumanRoleRatingEntry }> {
  const parsed = v.parse(UpsertHumanRoleRatingInputSchema, rawInput);
  return serializeWrite(async () => {
    const current = await loadHumanRoleRatingsStore(dataDirOverride);
    const next = upsertHumanRoleRating(current, parsed);
    await writeRatingsStoreAtomic(next, dataDirOverride);
    const slug = normalizeRaterSlug(parsed.raterName);
    const entry = next.ratings.find((r) => r.raterSlug === slug && r.roleKey === parsed.roleKey)!;
    return { store: next, entry };
  });
}

export async function deleteHumanRoleRating(
  rawInput: unknown,
  dataDirOverride?: string,
): Promise<{ readonly store: HumanRoleRatingsStore }> {
  const parsed = v.parse(RemoveHumanRoleRatingInputSchema, rawInput);
  return serializeWrite(async () => {
    const current = await loadHumanRoleRatingsStore(dataDirOverride);
    const next = removeHumanRoleRating(current, parsed.raterName, parsed.roleKey);
    await writeRatingsStoreAtomic(next, dataDirOverride);
    return { store: next };
  });
}
