import 'server-only';
import * as v from 'valibot';
import { LoopsFileSchema, type LoopsFile } from '~/lib/domain/schemas';
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';

export const LOOPS_FILENAME = 'loops.json';

export interface LoadedLoops {
  readonly loops: LoopsFile;
  readonly mtimeIso: string;
  readonly size: number;
}

export async function loadLoops(): Promise<LoadedLoops | null> {
  const full = safeResolve(getDataDir(), LOOPS_FILENAME);
  if (!full) return null;
  const loaded = await readCachedJson<LoopsFile>(full, (raw) => v.parse(LoopsFileSchema, raw));
  if (!loaded) return null;
  return {
    loops: loaded.data,
    mtimeIso: loaded.mtimeIso,
    size: loaded.size,
  };
}
