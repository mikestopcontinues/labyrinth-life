#!/usr/bin/env -S npx tsx

import { createRequire } from 'node:module';
import { getDb, type DbClient } from 'db';
import * as schema from 'db/schema';

type DrizzleKitApi = {
  pushSQLiteSchema: (
    imports: Record<string, unknown>,
    drizzleInstance: DbClient,
  ) => Promise<{ statementsToExecute: string[] }>;
};

const isDrizzleKitApi = (mod: unknown): mod is DrizzleKitApi =>
  typeof mod === 'object' &&
  mod !== null &&
  'pushSQLiteSchema' in mod &&
  typeof (mod as { pushSQLiteSchema?: unknown }).pushSQLiteSchema === 'function';

const require = createRequire(import.meta.url);
const apiModule: unknown = require('drizzle-kit/api');
if (!isDrizzleKitApi(apiModule)) {
  throw new Error('drizzle-kit/api does not export pushSQLiteSchema');
}
const { pushSQLiteSchema } = apiModule;

const db = getDb();
const pushed = await pushSQLiteSchema(schema, db);
if (pushed.statementsToExecute.length > 0) {
  await db.$client.batch(pushed.statementsToExecute, 'write');
}
console.log(`Applied ${pushed.statementsToExecute.length} SQLite schema statements.`);
