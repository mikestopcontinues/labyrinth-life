import 'server-only';
import { readFile, readdir, stat } from 'node:fs/promises';
import path from 'node:path';
import { env } from 'virtual:solid-env/server';

export function getDataDir(): string {
  return env.LABLIFE_DATA_DIR || env.LLLAB_DATA_DIR;
}

export function getAudienceDataDir(): string {
  return env.LLLAB_AUDIENCE_DATA_DIR || path.join(getDataDir(), 'audience');
}

export function getSoloDataDir(): string {
  return env.LLLAB_SOLO_DATA_DIR || getDataDir();
}

export function getSoloBggStudyFile(): string {
  return (
    env.LLLAB_SOLO_BGG_STUDY_FILE || path.join(getDataDir(), 'solo', 'solo_phase15_bgg_study.json')
  );
}

/** Rejects path traversal attempts and ensures resolved file stays inside rootDir. */
export function safeResolve(rootDir: string, relativePath: string): string | null {
  if (!relativePath || relativePath.includes('\0')) return null;
  const resolvedRoot = path.resolve(rootDir);
  const resolvedTarget = path.resolve(resolvedRoot, relativePath);
  if (resolvedTarget === resolvedRoot) return null;
  if (!resolvedTarget.startsWith(resolvedRoot + path.sep)) return null;
  return resolvedTarget;
}

interface CacheEntry {
  mtimeMs: number;
  size: number;
  value: unknown;
}

const jsonCache = new Map<string, CacheEntry>();

export async function readCachedJson<T>(
  absPath: string,
  parse: (raw: unknown) => T,
): Promise<{ data: T; mtimeIso: string; size: number } | null> {
  try {
    const info = await stat(absPath);
    if (!info.isFile()) return null;
    const hit = jsonCache.get(absPath);
    if (hit && hit.mtimeMs === info.mtimeMs && hit.size === info.size) {
      return {
        data: parse(hit.value),
        mtimeIso: info.mtime.toISOString(),
        size: info.size,
      };
    }
    const text = await readFile(absPath, 'utf8');
    const parsedRaw: unknown = JSON.parse(text);
    const value = parse(parsedRaw);
    jsonCache.set(absPath, { mtimeMs: info.mtimeMs, size: info.size, value: parsedRaw });
    return {
      data: value,
      mtimeIso: info.mtime.toISOString(),
      size: info.size,
    };
  } catch {
    return null;
  }
}

export async function listJsonFiles(
  dir: string,
): Promise<readonly { name: string; size: number; mtimeMs: number; mtimeIso: string }[]> {
  try {
    const entries = await readdir(dir, { withFileTypes: true });
    const jsonEntries = entries.filter((entry) => entry.isFile() && entry.name.endsWith('.json'));
    const stats = await Promise.all(
      jsonEntries.map(async (entry) => {
        const full = path.join(dir, entry.name);
        try {
          const info = await stat(full);
          return {
            name: entry.name,
            size: info.size,
            mtimeMs: info.mtimeMs,
            mtimeIso: info.mtime.toISOString(),
          };
        } catch {
          // Ignore transient write-in-progress files.
          return null;
        }
      }),
    );
    return stats
      .filter((item): item is NonNullable<typeof item> => item !== null)
      .toSorted((a, b) => a.name.localeCompare(b.name));
  } catch {
    return [];
  }
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
