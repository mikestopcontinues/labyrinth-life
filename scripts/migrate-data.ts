#!/usr/bin/env -S npx tsx

import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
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
 * - Copies SQLite databases together with `-wal` as an atomic unit and clears stale `-wal`/`-shm`
 *   so mismatched WAL frames can never corrupt a database.
 */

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
const legacySoloWorktreeDataDir = path.resolve(
  process.env.LABLIFE_LEGACY_SOLO_DATA_DIR?.trim() ||
    path.join(import.meta.dirname, '..', '..', 'labyrinth-life-solo', 'lllab-data'),
);
const legacyAudienceWorktreeDir = path.resolve(
  process.env.LABLIFE_LEGACY_AUDIENCE_DIR?.trim() ||
    path.join(import.meta.dirname, '..', '..', 'labyrinth-life-audience'),
);

export interface CopyStats {
  copied: number;
  skipped: number;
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
  copyFileSync(src, dst);
  utimesSync(dst, srcStat.atime, srcStat.mtime);
  stats.copied += 1;
  return 'copied';
}

function copyFilePreservingTimes(src: string, dst: string): void {
  const st = statSync(src);
  copyFileSync(src, dst);
  utimesSync(dst, st.atime, st.mtime);
}

function sqliteUnitMaxMtimeMs(baseSqlitePath: string): number {
  let maxMtime = existsSync(baseSqlitePath) ? statSync(baseSqlitePath).mtimeMs : -Infinity;
  const walPath = `${baseSqlitePath}-wal`;
  if (existsSync(walPath)) {
    maxMtime = Math.max(maxMtime, statSync(walPath).mtimeMs);
  }
  return maxMtime;
}

/**
 * Copies a SQLite `.sqlite` file together with its `-wal` journal as a single unit.
 * Never mixes a source `.sqlite` with an unrelated destination `-wal` or `-shm`.
 */
export function copySqliteUnitIfNewer(
  srcSqlite: string,
  dstSqlite: string,
  stats: CopyStats,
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
  copyFilePreservingTimes(srcSqlite, dstSqlite);

  const srcWal = `${srcSqlite}-wal`;
  const dstWal = `${dstSqlite}-wal`;
  if (existsSync(srcWal)) {
    copyFilePreservingTimes(srcWal, dstWal);
  } else if (existsSync(dstWal)) {
    rmSync(dstWal, { force: true });
  }

  // Always drop stale -shm so SQLite rebuilds the shared-memory index cleanly for the new DB/WAL.
  const dstShm = `${dstSqlite}-shm`;
  if (existsSync(dstShm)) {
    rmSync(dstShm, { force: true });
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

  // 2. Newer solo sweep SQLite DBs + solo-rules-report.json from labyrinth-life-solo worktree
  if (existsSync(legacySoloWorktreeDataDir)) {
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
