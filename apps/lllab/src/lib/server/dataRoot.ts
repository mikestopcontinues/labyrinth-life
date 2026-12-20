import { readFile, readdir, stat } from 'node:fs/promises';
import path from 'node:path';

export const DEFAULT_LLLAB_DATA_DIR =
  '/Users/mike/.gemini/antigravity/brain/6d3e3685-3aa0-4c5d-b96a-86835ff47971/lllab-data';

export const DEFAULT_AUDIENCE_DATA_DIR =
  '/Users/mike/Code/labyrinth-life-audience/data/audience';

export function getDataDir(): string {
  return process.env.LLLAB_DATA_DIR || DEFAULT_LLLAB_DATA_DIR;
}

export function getAudienceDataDir(): string {
  return process.env.LLLAB_AUDIENCE_DATA_DIR || DEFAULT_AUDIENCE_DATA_DIR;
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
  parse?: (raw: unknown) => T,
): Promise<{ data: T; mtimeIso: string; size: number } | null> {
  try {
    const info = await stat(absPath);
    if (!info.isFile()) return null;
    const hit = jsonCache.get(absPath);
    if (hit && hit.mtimeMs === info.mtimeMs && hit.size === info.size) {
      return {
        data: hit.value as T,
        mtimeIso: info.mtime.toISOString(),
        size: info.size,
      };
    }
    const text = await readFile(absPath, 'utf8');
    const parsedRaw: unknown = JSON.parse(text);
    const value = parse ? parse(parsedRaw) : (parsedRaw as T);
    jsonCache.set(absPath, { mtimeMs: info.mtimeMs, size: info.size, value });
    return {
      data: value,
      mtimeIso: info.mtime.toISOString(),
      size: info.size,
    };
  } catch {
    return null;
  }
}

export async function listJsonFiles(dir: string): Promise<
  readonly { name: string; size: number; mtimeMs: number; mtimeIso: string }[]
> {
  try {
    const entries = await readdir(dir, { withFileTypes: true });
    const out: { name: string; size: number; mtimeMs: number; mtimeIso: string }[] = [];
    for (const entry of entries) {
      if (!entry.isFile() || !entry.name.endsWith('.json')) continue;
      const full = path.join(dir, entry.name);
      try {
        const info = await stat(full);
        out.push({
          name: entry.name,
          size: info.size,
          mtimeMs: info.mtimeMs,
          mtimeIso: info.mtime.toISOString(),
        });
      } catch {
        // Ignore transient write-in-progress files.
      }
    }
    out.sort((a, b) => a.name.localeCompare(b.name));
    return out;
  } catch {
    return [];
  }
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
