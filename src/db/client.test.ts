// import

import { describe, test, expect } from 'vitest';
import { createDbClient, db, table } from './client';
import { createTestDb } from './testDb.mock';

// test

describe('createDbClient()', () => {
  test('throws when url is empty', () => {
    expect(() => createDbClient('')).toThrow('DB_URL is required');
  });

  test('creates a working in-memory SQLite database client with tables attached', async () => {
    const testDb = await createTestDb();
    expect(testDb.tables).toBe(table);

    const inserted = await testDb
      .insert(table.layout)
      .values({ name: 'test-layout', canon: true })
      .returning()
      .all();

    expect(inserted).toHaveLength(1);
    expect(inserted[0]!.name).toBe('test-layout');

    const queried = await testDb.query.layoutTable.findMany();
    expect(queried).toEqual(inserted);
  });

  test('default db proxy exposes tables lazily', () => {
    expect(db.tables).toBe(table);
  });
});
