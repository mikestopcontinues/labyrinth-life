import {
  existsSync,
  mkdirSync,
  mkdtempSync,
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

      // When src is strictly newer, dst is updated
      setMtimeSec(src, 1_700_002_000);
      const outcome2 = copyIfNewer(src, dst, stats);
      expect(outcome2).toBe('copied');
      expect(readFileSync(dst, 'utf8')).toBe('{"old":true}');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('copySqliteUnitIfNewer copies .sqlite + -wal atomically and drops stale -wal/-shm', () => {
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

      // Now dst gets a newer WAL write -> src unit with older mtime must NOT clobber either file
      writeFileSync(`${dstDb}-wal`, 'FRESH-DST-WAL');
      setMtimeSec(`${dstDb}-wal`, 1_700_001_000);
      writeFileSync(`${srcDb}-wal`, 'OLDER-SRC-WAL');
      setMtimeSec(`${srcDb}-wal`, 1_700_000_800);

      expect(copySqliteUnitIfNewer(srcDb, dstDb, stats)).toBe('skipped');
      expect(readFileSync(`${dstDb}-wal`, 'utf8')).toBe('FRESH-DST-WAL');

      // Now src WAL becomes strictly newer -> recursive dir copy moves both .sqlite and -wal together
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
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
