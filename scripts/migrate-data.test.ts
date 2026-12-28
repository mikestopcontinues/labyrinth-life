import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, expect, test } from 'vitest';
import { copyDirRecursive, copyIfNewer, copySqliteUnitIfNewer } from './migrate-data';

const setMtimeSec = (filePath: string, epochSec: number) => {
  const dt = new Date(epochSec * 1000);
  utimesSync(filePath, dt, dt);
};

const listTmpFiles = (dir: string): string[] =>
  existsSync(dir) ? readdirSync(dir).filter((name) => name.endsWith('.tmp')) : [];

const hasSqlite3Cli = (() => {
  try {
    execFileSync('sqlite3', ['--version'], { stdio: 'pipe' });
    return true;
  } catch {
    return false;
  }
})();

describe('scripts/migrate-data safety', () => {
  test('copyIfNewer NEVER overwrites a newer destination file even when file sizes differ', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lablife-migrate-test-'));
    try {
      const src = path.join(dir, 'src.json');
      const dst = path.join(dir, 'dst.json');
      writeFileSync(src, '{"old":true}');
      writeFileSync(dst, '{"newer":true,"grownPayload":"much-larger-content"}');
      setMtimeSec(src, 1_700_000_000);
      setMtimeSec(dst, 1_700_001_000);

      const stats = { copied: 0, skipped: 0 };
      const outcome = copyIfNewer(src, dst, stats);
      expect(outcome).toBe('skipped');
      expect(stats).toEqual({ copied: 0, skipped: 1 });
      expect(readFileSync(dst, 'utf8')).toContain('grownPayload');

      // When src is strictly newer, dst is atomically updated with zero leftover .tmp files
      setMtimeSec(src, 1_700_002_000);
      const outcome2 = copyIfNewer(src, dst, stats);
      expect(outcome2).toBe('copied');
      expect(readFileSync(dst, 'utf8')).toBe('{"old":true}');
      expect(listTmpFiles(dir)).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('copySqliteUnitIfNewer copies offline units atomically via temp staging and drops stale -wal/-shm', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lablife-migrate-sqlite-'));
    try {
      const srcDir = path.join(dir, 'src');
      const dstDir = path.join(dir, 'dst');
      const srcDb = path.join(srcDir, 'sweep.sqlite');
      const dstDb = path.join(dstDir, 'sweep.sqlite');

      // Seed dst with older DB + stale WAL + stale SHM
      const stats = { copied: 0, skipped: 0 };
      expect(copyIfNewer(srcDb, dstDb, stats)).toBe('skipped');

      // Create src (checkpointed, no WAL, newer mtime) and dst (older DB + stale WAL & SHM)
      mkdirSync(srcDir, { recursive: true });
      mkdirSync(dstDir, { recursive: true });
      writeFileSync(srcDb, 'NEW-CHECKPOINTED-DB');
      writeFileSync(dstDb, 'OLD-DB');
      writeFileSync(`${dstDb}-wal`, 'STALE-DST-WAL');
      writeFileSync(`${dstDb}-shm`, 'STALE-DST-SHM');
      setMtimeSec(dstDb, 1_700_000_000);
      setMtimeSec(`${dstDb}-wal`, 1_700_000_100);
      setMtimeSec(srcDb, 1_700_000_500);

      expect(copySqliteUnitIfNewer(srcDb, dstDb, stats)).toBe('copied');
      expect(readFileSync(dstDb, 'utf8')).toBe('NEW-CHECKPOINTED-DB');
      expect(existsSync(`${dstDb}-wal`)).toBe(false);
      expect(existsSync(`${dstDb}-shm`)).toBe(false);
      expect(listTmpFiles(dstDir)).toEqual([]);

      // Now dst gets a newer WAL write -> src unit with older mtime must NOT clobber either file
      writeFileSync(`${dstDb}-wal`, 'FRESH-DST-WAL');
      setMtimeSec(`${dstDb}-wal`, 1_700_001_000);
      writeFileSync(`${srcDb}-wal`, 'OLDER-SRC-WAL');
      setMtimeSec(`${srcDb}-wal`, 1_700_000_800);

      expect(copySqliteUnitIfNewer(srcDb, dstDb, stats)).toBe('skipped');
      expect(readFileSync(`${dstDb}-wal`, 'utf8')).toBe('FRESH-DST-WAL');

      // Now src WAL becomes strictly newer -> recursive dir copy stages and renames both .sqlite and -wal
      writeFileSync(srcDb, 'EVEN-NEWER-SRC-DB');
      writeFileSync(`${srcDb}-wal`, 'EVEN-NEWER-SRC-WAL');
      setMtimeSec(srcDb, 1_700_000_900);
      setMtimeSec(`${srcDb}-wal`, 1_700_002_000);
      writeFileSync(`${dstDb}-shm`, 'STALE-SHM-AGAIN');

      const recStats = { copied: 0, skipped: 0 };
      copyDirRecursive(srcDir, dstDir, recStats);
      expect(recStats).toEqual({ copied: 1, skipped: 0 });
      expect(readFileSync(dstDb, 'utf8')).toBe('EVEN-NEWER-SRC-DB');
      expect(readFileSync(`${dstDb}-wal`, 'utf8')).toBe('EVEN-NEWER-SRC-WAL');
      expect(existsSync(`${dstDb}-shm`)).toBe(false);
      expect(listTmpFiles(dstDir)).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test.runIf(hasSqlite3Cli)(
    'copySqliteUnitIfNewer snapshots live WAL SQLite databases via VACUUM INTO without torn writes or leftover .tmp files',
    () => {
      const dir = mkdtempSync(path.join(tmpdir(), 'lablife-migrate-wal-'));
      try {
        const srcDir = path.join(dir, 'src');
        const dstDir = path.join(dir, 'dst');
        mkdirSync(srcDir, { recursive: true });
        mkdirSync(dstDir, { recursive: true });

        const srcDb = path.join(srcDir, 'live.sqlite');
        const dstDb = path.join(dstDir, 'live.sqlite');

        // Create a real WAL-mode SQLite DB with uncheckpointed WAL frames
        execFileSync(
          'sqlite3',
          [
            srcDb,
            'PRAGMA journal_mode=WAL; CREATE TABLE runs(id INTEGER PRIMARY KEY, score INT); INSERT INTO runs VALUES (1, 10);',
          ],
          { stdio: 'pipe' },
        );
        execFileSync(
          'sqlite3',
          [srcDb, 'PRAGMA wal_autocheckpoint=0; INSERT INTO runs VALUES (2, 20), (3, 30);'],
          { stdio: 'pipe' },
        );

        // Seed an older destination DB with stale -wal and -shm sidecars
        execFileSync(
          'sqlite3',
          [
            dstDb,
            'CREATE TABLE runs(id INTEGER PRIMARY KEY, score INT); INSERT INTO runs VALUES (99, 999);',
          ],
          { stdio: 'pipe' },
        );
        writeFileSync(`${dstDb}-wal`, 'CORRUPT-STALE-DST-WAL');
        writeFileSync(`${dstDb}-shm`, 'CORRUPT-STALE-DST-SHM');
        setMtimeSec(dstDb, 1_700_000_000);
        setMtimeSec(`${dstDb}-wal`, 1_700_000_100);
        setMtimeSec(srcDb, 1_700_000_500);
        if (existsSync(`${srcDb}-wal`)) {
          setMtimeSec(`${srcDb}-wal`, 1_700_000_600);
        }

        const stats = { copied: 0, skipped: 0 };
        expect(copySqliteUnitIfNewer(srcDb, dstDb, stats)).toBe('copied');
        expect(stats).toEqual({ copied: 1, skipped: 0 });

        // Destination is a clean, self-contained snapshot with all WAL rows consolidated and zero sidecars/.tmp files
        expect(existsSync(`${dstDb}-wal`)).toBe(false);
        expect(existsSync(`${dstDb}-shm`)).toBe(false);
        expect(listTmpFiles(dstDir)).toEqual([]);

        const verifyOut = execFileSync(
          'sqlite3',
          [dstDb, 'PRAGMA integrity_check; SELECT count(*), sum(score) FROM runs;'],
          { encoding: 'utf8', stdio: 'pipe' },
        )
          .trim()
          .split('\n');
        expect(verifyOut).toEqual(['ok', '3|60']);

        // Second run is idempotent and skips because mtime matches the source WAL unit
        expect(copySqliteUnitIfNewer(srcDb, dstDb, stats)).toBe('skipped');
        expect(stats).toEqual({ copied: 1, skipped: 1 });

        // Fresh native-mtime DB (with sub-ms APFS/ext4 timestamp) is also idempotent on immediate re-run
        const freshSrc = path.join(srcDir, 'fresh-subms.sqlite');
        const freshDst = path.join(dstDir, 'fresh-subms.sqlite');
        execFileSync('sqlite3', [freshSrc, 'CREATE TABLE k(v INT); INSERT INTO k VALUES (7);'], {
          stdio: 'pipe',
        });
        const freshStats = { copied: 0, skipped: 0 };
        expect(copySqliteUnitIfNewer(freshSrc, freshDst, freshStats)).toBe('copied');
        expect(copySqliteUnitIfNewer(freshSrc, freshDst, freshStats)).toBe('skipped');
        expect(freshStats).toEqual({ copied: 1, skipped: 1 });

        // Missing sqlite3 CLI (ENOENT) cleanly falls back to atomic temp-staged copy
        const fallbackDst = path.join(dstDir, 'fallback.sqlite');
        const fallbackStats = { copied: 0, skipped: 0 };
        expect(
          copySqliteUnitIfNewer(srcDb, fallbackDst, fallbackStats, {
            sqlite3Bin: 'nonexistent-sqlite3-binary-lablife-test',
          }),
        ).toBe('copied');
        expect(existsSync(fallbackDst)).toBe(true);
        expect(listTmpFiles(dstDir)).toEqual([]);

        // Corrupt SQLite source fails cleanly without clobbering destination or leaving .tmp files
        const corruptSrc = path.join(srcDir, 'corrupt.sqlite');
        const protectedDst = path.join(dstDir, 'protected.sqlite');
        writeFileSync(
          corruptSrc,
          Buffer.concat([Buffer.from('SQLite format 3\0'), Buffer.alloc(64, 0xff)]),
        );
        writeFileSync(protectedDst, 'EXISTING-GOOD-DST');
        setMtimeSec(protectedDst, 1_700_000_000);
        setMtimeSec(corruptSrc, 1_700_005_000);

        expect(() =>
          copySqliteUnitIfNewer(corruptSrc, protectedDst, { copied: 0, skipped: 0 }),
        ).toThrow();
        expect(readFileSync(protectedDst, 'utf8')).toBe('EXISTING-GOOD-DST');
        expect(listTmpFiles(dstDir)).toEqual([]);
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    },
  );
});
