import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { describe, expect, test } from 'vitest';
import { openSqliteReadOnlyWal } from './sqliteWal';

describe('openSqliteReadOnlyWal', () => {
  test('enforces query_only while allowing concurrent WAL writes without lockout', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lllab-wal-test-'));
    const dbPath = path.join(dir, 'test.sqlite');
    try {
      const writer = new DatabaseSync(dbPath);
      writer.exec('PRAGMA journal_mode = WAL; CREATE TABLE kv (k TEXT PRIMARY KEY, v INTEGER);');
      writer.prepare('INSERT INTO kv (k, v) VALUES (?, ?)').run('a', 1);

      const reader = openSqliteReadOnlyWal(dbPath);
      try {
        const row = reader.prepare('SELECT v FROM kv WHERE k = ?').get('a') as { v: number };
        expect(row.v).toBe(1);

        // Mutations through the reader handle must fail under PRAGMA query_only = ON
        expect(() => {
          reader.prepare('INSERT INTO kv (k, v) VALUES (?, ?)').run('b', 2);
        }).toThrow();

        // Concurrent writes through the WAL writer must succeed while reader is open
        writer.prepare('INSERT INTO kv (k, v) VALUES (?, ?)').run('b', 2);
        const rowB = reader.prepare('SELECT v FROM kv WHERE k = ?').get('b') as { v: number };
        expect(rowB.v).toBe(2);
      } finally {
        reader.close();
        writer.close();
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
