#!/usr/bin/env -S npx tsx

import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import {
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readSync,
  renameSync,
  rmSync,
  statSync,
  utimesSync,
} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Idempotent, non-destructive migrator that consolidates scattered local research data
 * (legacy Antigravity brain directories and sibling worktrees) into the single canonical
 * `LABLIFE_DATA_DIR` (`~/.local/share/lablife` by default).
 *
 * - Never overwrites newer destination files (strictly checks mtime; never clobbers on size diff).
 * - Explicitly skips legacy CQR v2 `bgg-cqr-runtime-model.json` when copying from the
 *   audience worktree so v3 runtime weights are never downgraded.
 * - Snapshots live SQLite databases atomically via `sqlite3` `VACUUM INTO` into a staged temp file
 *   followed by atomic `rename` (with offline temp-staged fallback when `sqlite3` is unavailable),
 *   preventing torn `(db, wal)` overwrites and clearing stale destination `-wal`/`-shm` only after
 *   atomic replacement succeeds.
 */

const SQLITE3_HEADER_MAGIC = Buffer.from('SQLite format 3\0', 'ascii');

const home = os.homedir();
const targetDir = path.resolve(
  process.env.LABLIFE_DATA_DIR?.trim() || path.join(home, '.local', 'share', 'lablife'),
);

const legacyBrainDataDir = path.join(
  home,
  '.gemini',
  'antigravity',
  'brain',
  '6d3e3685-3aa0-4c5d-b96a-86835ff47971',
  'lllab-data',
);
const legacySoloScratchDir = path.join(
  home,
  '.gemini',
  'antigravity',
  'brain',
  '3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67',
  'scratch',
);
const legacySoloWorktreeDataDir = process.env.LABLIFE_LEGACY_SOLO_DATA_DIR?.trim()
  ? path.resolve(process.env.LABLIFE_LEGACY_SOLO_DATA_DIR.trim())
  : null;
const legacyAudienceWorktreeDir = path.resolve(
  process.env.LABLIFE_LEGACY_AUDIENCE_DIR?.trim() ||
    path.join(import.meta.dirname, '..', '..', 'labyrinth-life-audience'),
);

export interface CopyStats {
  copied: number;
  skipped: number;
}

export interface CopySqliteOptions {
  /**
   * Path to `sqlite3` CLI for online `VACUUM INTO` snapshots.
   * Defaults to `'sqlite3'`. Pass `null` to force offline atomic temp-staged copy.
   */
  readonly sqlite3Bin?: string | null;
}

function makeStagedTempPath(dst: string): string {
  const nonce = randomBytes(6).toString('hex');
  return path.join(path.dirname(dst), `.${path.basename(dst)}.${String(process.pid)}.${nonce}.tmp`);
}

function copyFilePreservingTimes(src: string, dst: string): void {
  const st = statSync(src);
  copyFileSync(src, dst);
  utimesSync(dst, st.atimeMs / 1000, Math.ceil(st.mtimeMs) / 1000);
}

export function copyIfNewer(src: string, dst: string, stats: CopyStats): 'copied' | 'skipped' {
  if (!existsSync(src)) return 'skipped';
  const srcStat = statSync(src);
  if (existsSync(dst)) {
    const dstStat = statSync(dst);
    if (dstStat.mtimeMs >= srcStat.mtimeMs) {
      stats.skipped += 1;
      return 'skipped';
    }
  }
  mkdirSync(path.dirname(dst), { recursive: true });
  const staged = makeStagedTempPath(dst);
  try {
    copyFileSync(src, staged);
    utimesSync(staged, srcStat.atimeMs / 1000, Math.ceil(srcStat.mtimeMs) / 1000);
    renameSync(staged, dst);
  } finally {
    rmSync(staged, { force: true });
  }
  stats.copied += 1;
  return 'copied';
}

function sqliteUnitMaxMtimeMs(baseSqlitePath: string): number {
  let maxMtime = existsSync(baseSqlitePath) ? statSync(baseSqlitePath).mtimeMs : -Infinity;
  const walPath = `${baseSqlitePath}-wal`;
  if (existsSync(walPath)) {
    maxMtime = Math.max(maxMtime, statSync(walPath).mtimeMs);
  }
  return maxMtime;
}

function hasSqlite3Header(filePath: string): boolean {
  const fd = openSync(filePath, 'r');
  try {
    const header = Buffer.alloc(SQLITE3_HEADER_MAGIC.length);
    const bytesRead = readSync(fd, header, 0, header.length, 0);
    return bytesRead === header.length && header.equals(SQLITE3_HEADER_MAGIC);
  } finally {
    closeSync(fd);
  }
}

function isErrnoCode(err: unknown, code: string): boolean {
  return typeof err === 'object' && err !== null && 'code' in err && err.code === code;
}

function tryVacuumIntoSnapshot(srcSqlite: string, stagedDst: string, sqlite3Bin: string): boolean {
  const escapedDst = stagedDst.replaceAll("'", "''");
  try {
    execFileSync(
      sqlite3Bin,
      ['-bail', srcSqlite, `PRAGMA busy_timeout=5000; VACUUM INTO '${escapedDst}';`],
      { stdio: 'pipe' },
    );
    return true;
  } catch (err: unknown) {
    if (isErrnoCode(err, 'ENOENT')) {
      return false;
    }
    throw err;
  }
}

/**
 * Copies a SQLite `.sqlite` database cleanly without torn `(db, wal)` in-place overwrites.
 *
 * - For real SQLite3 files when `sqlite3` CLI is available, takes a transactionally consistent
 *   online snapshot via `VACUUM INTO '<stagedTmp>'` (folding any live `-wal` frames into a
 *   self-contained snapshot), atomically renames into place, and only then removes stale
 *   destination `-wal`/`-shm` sidecars.
 * - Falls back to atomic temp-staged copy + rename when `sqlite3` is unavailable or the source
 *   file is not a SQLite3 database.
 */
export function copySqliteUnitIfNewer(
  srcSqlite: string,
  dstSqlite: string,
  stats: CopyStats,
  options?: CopySqliteOptions,
): 'copied' | 'skipped' {
  if (!existsSync(srcSqlite)) return 'skipped';
  const srcMtime = sqliteUnitMaxMtimeMs(srcSqlite);
  if (existsSync(dstSqlite)) {
    const dstMtime = sqliteUnitMaxMtimeMs(dstSqlite);
    if (dstMtime >= srcMtime) {
      stats.skipped += 1;
      return 'skipped';
    }
  }

  mkdirSync(path.dirname(dstSqlite), { recursive: true });
  const dstWal = `${dstSqlite}-wal`;
  const dstShm = `${dstSqlite}-shm`;
  const stagedDb = makeStagedTempPath(dstSqlite);
  const srcWal = `${srcSqlite}-wal`;
  const hasSrcWal = existsSync(srcWal);
  const stagedWal = hasSrcWal ? makeStagedTempPath(dstWal) : null;

  try {
    const sqlite3Bin = options?.sqlite3Bin === undefined ? 'sqlite3' : options.sqlite3Bin;
    let snapshottedOnline = false;
    if (sqlite3Bin !== null && hasSqlite3Header(srcSqlite)) {
      snapshottedOnline = tryVacuumIntoSnapshot(srcSqlite, stagedDb, sqlite3Bin);
    }

    if (snapshottedOnline) {
      const srcAtimeMs = statSync(srcSqlite).atimeMs;
      utimesSync(stagedDb, srcAtimeMs / 1000, Math.ceil(srcMtime) / 1000);
      renameSync(stagedDb, dstSqlite);
      // Remove stale -wal/-shm ONLY after atomic rename of the self-contained snapshot.
      rmSync(dstWal, { force: true });
      rmSync(dstShm, { force: true });
    } else {
      // Offline / non-SQLite fallback: stage all source files first before touching destination.
      copyFilePreservingTimes(srcSqlite, stagedDb);
      if (stagedWal !== null) {
        copyFilePreservingTimes(srcWal, stagedWal);
      }

      renameSync(stagedDb, dstSqlite);
      if (stagedWal !== null) {
        renameSync(stagedWal, dstWal);
      } else {
        rmSync(dstWal, { force: true });
      }
      // Always drop stale -shm so SQLite rebuilds the shared-memory index cleanly.
      rmSync(dstShm, { force: true });
    }
  } finally {
    rmSync(stagedDb, { force: true });
    rmSync(`${stagedDb}-wal`, { force: true });
    rmSync(`${stagedDb}-shm`, { force: true });
    if (stagedWal !== null) {
      rmSync(stagedWal, { force: true });
    }
  }

  stats.copied += 1;
  return 'copied';
}

export function copyDirRecursive(
  srcDir: string,
  dstDir: string,
  stats: CopyStats,
  skipNames: ReadonlySet<string> = new Set(),
): void {
  if (!existsSync(srcDir)) return;
  mkdirSync(dstDir, { recursive: true });
  for (const entry of readdirSync(srcDir, { withFileTypes: true })) {
    if (
      skipNames.has(entry.name) ||
      entry.name.endsWith('.tmp') ||
      entry.name.endsWith('.sqlite-wal') ||
      entry.name.endsWith('.sqlite-shm')
    ) {
      continue;
    }
    const srcPath = path.join(srcDir, entry.name);
    const dstPath = path.join(dstDir, entry.name);
    if (entry.isDirectory()) {
      copyDirRecursive(srcPath, dstPath, stats, skipNames);
    } else if (entry.isFile()) {
      if (entry.name.endsWith('.sqlite')) {
        copySqliteUnitIfNewer(srcPath, dstPath, stats);
      } else {
        copyIfNewer(srcPath, dstPath, stats);
      }
    }
  }
}

function main(): void {
  const stats: CopyStats = { copied: 0, skipped: 0 };
  mkdirSync(targetDir, { recursive: true });

  // 1. Primary legacy lllab-data (v9-sweep.sqlite, audience/, loops.json, ablations/, solo-*.sqlite, jobs)
  copyDirRecursive(legacyBrainDataDir, targetDir, stats, new Set(['.DS_Store', 'archive']));

  // 2. Optional solo sweep SQLite DBs + solo-rules-report.json when LABLIFE_LEGACY_SOLO_DATA_DIR is set
  if (legacySoloWorktreeDataDir && existsSync(legacySoloWorktreeDataDir)) {
    for (const entry of readdirSync(legacySoloWorktreeDataDir, { withFileTypes: true })) {
      if (!entry.isFile()) continue;
      if (entry.name.endsWith('.sqlite')) {
        copySqliteUnitIfNewer(
          path.join(legacySoloWorktreeDataDir, entry.name),
          path.join(targetDir, entry.name),
          stats,
        );
      } else if (entry.name.endsWith('.json')) {
        copyIfNewer(
          path.join(legacySoloWorktreeDataDir, entry.name),
          path.join(targetDir, entry.name),
          stats,
        );
      }
    }
  }

  // 3. Solo BGG study JSONs from legacy scratch directory into $LABLIFE_DATA_DIR/solo/
  if (existsSync(legacySoloScratchDir)) {
    for (const entry of readdirSync(legacySoloScratchDir, { withFileTypes: true })) {
      if (!entry.isFile()) continue;
      if (
        entry.name.startsWith('solo_') &&
        (entry.name.endsWith('.json') || entry.name.endsWith('.jsonl'))
      ) {
        copyIfNewer(
          path.join(legacySoloScratchDir, entry.name),
          path.join(targetDir, 'solo', entry.name),
          stats,
        );
      }
    }
  }

  // 4. Raw BGG corpus cache from labyrinth-life-audience/.cache/bgg -> $LABLIFE_DATA_DIR/bgg-cache/
  copyDirRecursive(
    path.join(legacyAudienceWorktreeDir, '.cache', 'bgg'),
    path.join(targetDir, 'bgg-cache'),
    stats,
  );

  // 5. Any missing audience study JSONs from labyrinth-life-audience/data/audience (NEVER overwrite v3 runtime model!)
  const audienceSrc = path.join(legacyAudienceWorktreeDir, 'data', 'audience');
  const audienceDst = path.join(targetDir, 'audience');
  if (existsSync(audienceSrc)) {
    mkdirSync(audienceDst, { recursive: true });
    for (const entry of readdirSync(audienceSrc, { withFileTypes: true })) {
      if (!entry.isFile() || !entry.name.endsWith('.json')) continue;
      if (entry.name === 'bgg-cqr-runtime-model.json') continue; // Preserve v3 over legacy v2
      const dst = path.join(audienceDst, entry.name);
      if (!existsSync(dst)) {
        copyIfNewer(path.join(audienceSrc, entry.name), dst, stats);
      }
    }
  }

  process.stdout.write(
    `Migrated LabLife data root -> ${targetDir} (copied=${String(stats.copied)}, up-to-date=${String(stats.skipped)})\n`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  main();
}
