import 'server-only';
import { DatabaseSync } from 'node:sqlite';

/**
 * Opens an existing SQLite database for safe read-only queries against live WAL writers.
 *
 * CRITICAL WAL Safety: never pass `{ readOnly: true }` to `DatabaseSync`, which locks out
 * concurrent WAL writers on `-shm` when they rotate checkpoints, and never pass `{ timeout }`
 * (unsupported in `@types/node@22`). Enforce read-only + busy wait via PRAGMAs instead.
 */
export function openSqliteReadOnlyWal(dbPath: string, busyTimeoutMs = 5000): DatabaseSync {
  const db = new DatabaseSync(dbPath);
  db.exec(
    `PRAGMA query_only = ON; PRAGMA busy_timeout = ${Math.max(0, Math.trunc(busyTimeoutMs))};`,
  );
  return db;
}
